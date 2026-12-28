# Forecast publication

The `lab-forecaster` container publishes the exogenous forecasts (PV generation, base load) as
retained MQTT messages, so any consumer (the VEN, the home project's advisor) reads one source
over MQTT only. The container needs the broker and its own cache; no InfluxDB.

## Topics

Under `<root>/forecast/<site>/`, all retained, QoS 1 (the PV transform's request and reply topics, not
retained, are in "PV transform"):

| Topic | Content |
|---|---|
| `pv/<array_id>/power_kw` | natural PV generation of one array (the id of the PV asset in the VEN profile) |
| `pv/total/power_kw` | the sum of the arrays, slot by slot |
| `pv_far/total/power_kw` | the site's far PV series: 3 h steps after the hourly series, from the weather's `samples_3h` (see "Far PV series") |
| `base_load/power_kw` | base-load consumption, hourly steps, 48 h (published when the profile switches the base-load measurement on) |
| `status` | state, input ages, snow state per array, the location guard (`location_guard`: `no_reference`, `within` or `moved` with `distance_km`, see weather_forecast.md "Location guard"), `producer_id`; last will sets `offline` |

`total` is reserved and is never an array id. `pv_far` is a series family of its own, so a consumer of `pv/` never sees it. Names are built only by
`ForecastTopics` (`lab-forecast/src/forecast_payload.rs`), which refuses wildcards and separators.

## Payload

One JSON object per series: `schema_version`, `generated_at`, `valid_until`, `model_version`,
`producer_id`, `start`, `step_s`, `values` (average kW per step), `confidence`, `coverage_h`, and the
declarations `quantity`, `unit`, `sign`, `reading` (plus `curtailment` for PV). The wire carries
the whole contract; see `docs/reference/WIRE_PROFILE.md#v4`. Payloads are built by
`ForecastPayload::pv_natural` / `base_load`, which cannot produce an undeclared one, and read by
`ForecastPayload::parse`, the one validator for producer and consumer.

## Freshness and health

The producer republishes at every recompute, also when nothing changed, so `generated_at` is a
heartbeat. A consumer treats a series past `valid_until` as stale (`is_fresh`). `coverage_h` is the horizon
actually delivered: at most what the weather feed provides (PV) and 48 h (base load), never padded. Status states:
`ok`, `cold_start`, `weather_stale`, `degraded`, `offline`. One producer per site: a second
container refuses to start while another producer's status is live (`ForecastStatus::is_live`); it logs the
conflict and exits non-zero without publishing.

## Where the logic lives

`lab-forecast` holds the PV physics (`solar`, `pv_snow`), the weather types and parse
(`weather`, `weather_wire`), the profile parameters (`pv_params`) and this payload. It reads no
clock, socket or file. The VEN re-exports these and keeps an in-process fallback.

## Running it

The service `lab-forecaster` (`forecaster/Dockerfile`, compose service in `VEN/docker-compose.yml`; `test-forecaster` in
`tests/docker-compose.test.yml`) reads its settings from the environment (`forecaster/src/config.rs`):

| Variable | Meaning | Default |
|---|---|---|
| `FORECASTER_MQTT_HOST`, `_PORT`, `_USERNAME`, `_PASSWORD` | the broker (plaintext) | host required, port 1883 |
| `FORECASTER_MQTT_ROOT` | `<root>` of every topic: weather and measurement in, forecast out | `openadr-lab` |
| `FORECASTER_SITE_ID` | `<site>` of every topic | required |
| `FORECASTER_PROFILE_PATH` | a VEN profile YAML; its `type: pv` assets with a `weather:` block are the arrays | required |
| `FORECASTER_PRODUCER_ID` | who publishes; a second container with another id is refused while this one is live | hostname |
| `FORECASTER_FRESHNESS_MINUTES` | `valid_until - generated_at`, and the oldest weather forecast still used | 90 |
| `FORECASTER_RECOMPUTE_SECONDS` | heartbeat besides every new weather forecast | 900 |
| `PV_FIT_REFERENCE_LAT_DEG`, `_LON_DEG` | the position the PV constants were fitted at, for the location guard (both or neither; host `VEN/.env` only) | none |
| `FORECASTER_CACHE_PATH` | file keeping the base-load history across restarts; empty turns it off | `/data/base_load_cache.jsonl` |

It reads `<root>/weather/<site>/forecast` and, when a profile array switches `measurement` on,
`<root>/measurement/<site>/pv` and, when the base-load asset switches `measurement` on, `<root>/measurement/<site>/base_load`; it needs nothing else. A `SIGTERM` publishes the retained status `offline`.
Per hourly weather sample the value is the weather model's PV output at the start of that hour, declared as the average
over the step; the first sample is the weather feed's already-past hour, so a reader skips slots before now.

To look at a forecast by hand, read the retained message; it arrives at once on subscribing:
`mosquitto_sub -h <broker> -t 'openadr-lab/forecast/<site>/pv/total/power_kw' -C 1` (likewise `.../base_load/power_kw` and `.../status`).
There is deliberately no HTTP endpoint: MQTT is the one channel (Decisions, below).

The first log line names the site and every topic: the forecaster's `forecaster starting` carries `site`,
`publishes_under` (`ForecastTopics::site_root`) and `subscribes` (`FeedTopics::all`, the list it subscribes to); the
VEN's `forecast feed: MQTT subscriber configured` lists its topics. A wrong site id (a compose default against the
live one) therefore shows in the first lines, not as series that never arrive.

Where the code is: `forecaster/src/engine.rs` (the decision), `dispatch.rs` (message routing and the single-producer guard),
`config.rs`, `runtime.rs` (the broker session). `base_load.rs` keeps the measured load in 10-minute buckets and calls the shared learner (`lab-forecast/src/base_load_learner.rs`, the one the VEN uses); `cache.rs` is the cache file text. The VEN reading these topics follows.

## Base load

`base_load/power_kw` is hourly, 48 values, starting at the hour that contains `generated_at`; `values[i]` is the learned typical
consumption for that weekday and hour, times a seasonal factor. Until the history clears the learner's gate (100 samples) the
series is flat at the mean of what exists, or 0.4 kW with no history at all, `model_version` is `base-load-cold-start-1`, and the
status state is `cold_start`; a learned series says `base-load-profile-1`. The base load is published also while the weather is stale.
Deleting the cache file loses only learned history.

## Far PV series

`pv_far/total/power_kw` carries the site's PV for the days after the hourly series, from the weather message's
three-hour samples (`samples_3h`, schema 1.5.0, about 9 days). It is for display (the home console's 9-day curve via the
digest); the VEN does not subscribe to it. `step_s` 10800, `start` the first three-hour period (it covers the end of the hourly
series, so the two overlap by up to 2 h; SRF's grid rarely meets that end), one value per period, `model_version` `pv-far-2026-12-27`, natural PV, the same
freshness as the other series. No three-hour samples: no far series. Periods that are not 3 h back to back, or a
`samples_3h` that breaks the bounds: no far series, the problem is logged, and the hourly series are published as usual.

Every PV series names its model by the fit its arrays run on (weather_forecast.md, "The PV model"):
an array's series carries the `fit` of its `weather:` block (`pv-2026-12-27`; the defaults' fit,
`pv_profile::DEFAULT_FIT`, when the block has none), the site total the distinct fits of its arrays
joined by `+` (`pv_model::model_version`), and the far series the same names as `pv-far-<date>`
(`far_pv::model_version`). A refit commits a new name, so series of two fits are never confused.

The far model (`lab-forecast/src/far_pv.rs`) runs the hourly PV model (`weather_pv_forecast_series`) on derived hourly samples:
- SRF stamps a three-hour period at its end. Its irradiance equals the hourly value at the same stamp: the mean over the
  period's LAST hour, not over the period and not an instant (checked on SRF's answer of 2026-11-25..27; a period ending
  16:00 local in December still carries 72 W/m², about 40 min before sunset). So the irradiance is not interpolated.
  The clear-sky index of each last hour (its GHI / that hour's mean clear-sky GHI, `solar::hour_clear_sky` as the hour
  model takes it) sits at the hour's middle and is interpolated linearly onto the middles of the three hours of each
  period, then multiplied by each hour's mean clear-sky GHI. An hour with under 150 W/m² mean clear-sky GHI gives no index: at low sun
  SRF's GHI runs well above the clear-sky model's share (14 Dec 2026: 0.58 of clear sky in the hour before sunset,
  0.34–0.42 the rest of the day), and in winter that hour is the afternoon period's only one, so its index lifted the
  whole afternoon by about 15 % (test `far_pv_series_a_bright_hour_before_sunset_does_not_lift_the_afternoon`, the
  lab's west array against the same day read hour by hour); beyond the first and last index the nearest one holds; each index is clamped to 0..1.5 as in the hour model.
  Dividing an hour mean by the clear sky at one instant (the period end) made the index explode at dusk: T-OL-03 as first
  deployed put each day's peak in 13:00–16:00 local at about twice the hourly model's energy.
- The last hourly sample is the first hour read, so the far series joins the hourly one; the test
  `far_pv_series_matches_the_hourly_model_on_a_real_day` holds the far model to the hourly one on SRF's real 26 Nov 2026.
- Temperature is SRF's value at the period end, interpolated between ends.
- Snowfall is the period's rate, `irradiance_variability` comes from the period's
  `sunshine_minh` (the weather feed's formula 1 − |2·s/60 − 1|).
- Each array starts from the snow state the hourly series just observed; the arrays are summed, and each step is the mean of
  its three hours. `confidence` is the mean `slot_confidence` of the hours (the 0.2 floor beyond 48 h, times
  1 − variability).

## PV transform

The forecaster also turns weather hours that a caller sends into PV: what the live PV model makes of
any hours, past ones included. The home coordinator's `pv_rebuild` uses it to rebuild the look-back
history from stored past forecasts, so the model is never copied into another repo. Contract v2, agreed
with the home coordinator on 2026-12-27; code in `lab-forecast/src/pv_transform.rs`, routed by
`forecaster/src/dispatch.rs`.

- **Topics.** Requests go to `<root>/forecast/<site>/pv_transform/request`. Each reply goes once to the
  topic the request names in `reply_to`, which must lie under `<root>/forecast/<site>/pv_transform/reply/`
  (`feed_topics::pv_transform_reply_prefix`). QoS 1, not retained.
- **Request.** `{"v": 2, "request_id", "reply_to", "issued_at"?, "series": [{"valid_at", "ghi_w_m2",
  "temperature_c", "sky_condition"?, "symbol_id"?, "wind_speed_kmh"?, "new_snowfall_cm"?}]}`, 1 to 72
  hours, `valid_at` the hour start (UTC) and rising strictly.
  - `sky_condition` is the weather message's vocabulary. A caller that holds only SRF's raw `symbol_id`
    sends that instead; it is mapped by `lab-forecast/src/srf_symbol.rs`, the repo's one copy of the
    weather publisher's table (the sign is dropped; an unlisted code is `unknown`).
  - If both are present, `sky_condition` wins.
- **Reply.** `{"v": 2, "request_id", "model_version", "location_guard", "series":
  [{"valid_at", "kw", "snow_possible"}]}`.
  - `kw` is the site total over all arrays, the hour's mean AC power. It is computed by
    `solar::weather_pv_forecast_series`, the function the live forecast uses, with the snow state starting
    clear. An hour without GHI or temperature gets a null `kw`.
  - The sun is placed at the location of the last live weather message, and `location_guard` is that
    location's guard (as in the status).
  - `model_version` is the live site total's, the fit the arrays run on (`pv-2026-12-27`): a refit
    changes it, and runs with different names are not comparable.
- **Errors.** `{"v": 2, "request_id", "error", "detail"}`, where `error` is one of:
  - `bad_request`: wrong `v`, an empty series, hours out of order, a fractional `symbol_id`, or a body
    that does not parse;
  - `too_large`: more than 72 hours;
  - `not_ready`: no weather message since the start, so the sun's position is unknown; retry later;
  - `internal`: the profile has no weather-sourced array.
  A request without a `request_id` and an own `reply_to` is not answered, only logged. Every answer is
  logged with its id and hour count.

## The VEN reads them

A VEN with `FORECAST_MQTT_HOST` set (ven-1 on Node1; `FORECAST_MQTT_PORT`, `_ROOT`, `_SITE_ID` as for the weather feed)
subscribes to the topic of each PV array of its profile and to `base_load/power_kw` (`VEN/src/forecast_feed.rs`). Every message
goes through `ForecastPayload::parse`; the latest valid payload per series is kept in `AppState` (`ReceivedForecasts`,
`lab-forecast/src/received_forecasts.rs`), a refused message is recorded with its reason and leaves the older payload in place.

- **PV:** each tick, `resolve_weather_pv_for_tick` asks `choose_pv_series` (`lab-forecast/src/received_pv.rs`): the received
  series while `now <= valid_until` and declared `generation_positive`, else the VEN's own weather computation (the physics run
  only then). The chosen slots go to the PV asset as before (`TickOverrides.pv_weather_forecast`); the asset stays the only
  interpreter. A received series carries the forecaster's snow state, so its slots leave the asset's snow observation nothing
  to add. The `/forecast` API uses the same choice (`build_received_pv_forecast`).
- **Base load:** the series goes to the base-load asset whose measurement the profile switches on
  (`TickOverrides.base_load_received`); `BaseLoad::forecast_kw_at` answers from it inside its steps, from the learned heuristic
  beyond, and from the profile baseline last.
- **Fallback:** nothing configured, nothing received, a stale or refused series: the VEN computes its own, as before the
  forecaster existed. Units are kW both ways; the sign is the VEN's own (generation positive inside the asset, negated in
  `AssetForecast`) and conversion happens only where the payload becomes slots.
- **Shown:** `GET /weather` carries `forecast_sources` (source in use per series, `model_version`, age of the newest message,
  refusal reason); the VEN UI's Weather page lists them (`ForecastSourcePanel`).
- **Scored:** `forecast_accuracy_samples` has a `model_version` column (schema v13); a sample whose series came from the
  forecaster names its model, one from the VEN's own computation is NULL.

## Tests

- Contract, topics, received-forecast store, source choice: unit tests in `lab-forecast/src/forecast_payload.rs`,
  `received_forecasts.rs`, `received_pv.rs`, `base_load_learner.rs`; the forecaster's decisions in
  `forecaster/src/engine.rs` and `dispatch.rs`.
- The far series: `lab-forecast/src/far_pv.rs` (model), `weather_wire.rs` (`samples_3h` parse), `forecaster/src/engine.rs`
  and `dispatch.rs` (published beside the hourly series, a bad far forecast costs only the far series).
- The PV transform: `lab-forecast/src/pv_transform_tests.rs` (validation, the live series per hour, the wire
  shape), `srf_symbol.rs` (the table), `forecaster/src/dispatch.rs` (reply topic, not ready, foreign topic).
- The container on a real broker: `tests/features/forecast_publication.feature` (`test-forecaster`, VEN-1's site),
  including the far series and a PV transform round trip.
- The VEN as a consumer: `tests/features/ven_forecast_feed.feature` (`test-ven-forecast-feed` on its own site
  `forecast-feed`; its messages are copies of the test-forecaster's, so the forecasts it retains never reach
  test-ven-1, whose weather scenarios expect the in-process forecast).

## Decisions

- **One implementation, one crate.** The PV physics, snow observation, base-load learner and the payload with its
  validator live in `lab-forecast`, called by the forecaster and by the VEN fallback; `lab-core` stays thin. Rejected:
  the forecaster depending on the VEN crate (ring rules), a re-implementation (a second copy).
- **Site settings from the VEN profile.** Array geometry and rating are declared once in `VEN/profiles/*.yaml`; the
  forecaster reads the same keys. No own config.
- **The VEN keeps its in-process fallback**, from the same shared functions; a received series enters the PV and
  base-load assets as an injected parameter, so each asset stays the only interpreter of its forecast.
- **The forecaster owns the snow observation** for the series it publishes (the same function as the PV asset), so
  its series equals the VEN's own computation for the same weather and measurement. The VEN keeps its own snow state
  only for its fallback: duplicated state, one function.
- **Invalid and unknown messages** (an unknown major `schema_version`, a missing declaration, a non-numeric value) are
  refused by `ForecastPayload::parse`; the OpenADR `PayloadReader` does not apply to these topics.
- **Cache, not a database.** A JSON-lines file of 10-minute buckets, rebuilt from the live measurement; losing it costs
  only learned history (a warm start from older measurements is GB-71).
- **MQTT is the one channel; no HTTP view (user, 2026-11-07).** The VEN already depends on the broker; retained
  messages serve any number of readers (VEN, digest, coordinator, dashboard) without the producer knowing them;
  `valid_until` and the status last will give freshness and liveness without polling; a forecast request can never hang
  the planner. A `GET /forecast/...` would only add curl-ability, which `mosquitto_sub -C 1` already gives. Reopen only
  if a consumer without MQTT appears.
- **Far PV from the clear-sky index, in 3 h steps, total only** (T-OL-03, R-209 of the home project). Interpolating W/m²
  between the periods' last hours would shift the morning's sun and cut each day into triangles; one value per period from
  its reading would be up to 3 h off at sunrise and sunset. A 1 h step would suggest detail the data does not carry. One
  site curve is what the console shows; per-array far series would be topics nobody reads.
