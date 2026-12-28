# Weather Forecast Feature — Architecture

VEN ingests an external weather forecast over MQTT and uses it to compute a
physics-based PV generation forecast, as an alternative to the sin-model
forecast used when no weather feed is configured. This document is the
architecture reference for that feature: the transport, the Rust-side data
structures, the PV transposition physics, the sky-condition/variability
signal, the snow-cover model, and the MQTT wire contract a plugin publisher
must implement.

The weather feed is the VEN's canonical *exogenous driver* — an input the site
cannot influence, sourced externally precisely because we have no privileged
information about it. For how that fits the overall forecasting model (and why
the *endogenous* half, curtailment, can never be outsourced) see
[forecasting_model.md](forecasting_model.md).

Implemented in `lab-forecast` (`weather.rs`, `solar.rs`, `pv_model.rs`, `pv_params.rs`, `pv_profile.rs`,
`pv_snow.rs`, re-exported by the VEN's `entities/`), `controller/weather_port.rs`, `VEN/src/weather.rs` (the
MQTT adapter), `routes/weather.rs` (`GET /weather`), the VEN UI Weather tab
(`VEN/ui/src/pages/Weather.tsx`), the simulator's PV ground truth
(`simulator/mod.rs`, `simulator/pv_preview.rs`, `tasks/sim_tick/`), and
profile config (`profile/weather_pv.rs`: each PV asset's own `weather:` block in
`VEN/profiles/ven-{1,2,3}.yaml`, W5b — one geometry and rating per array, so an east and a west
array get different power curves from the same raw forecast; the site-level `weather_pv:`
section is refused with the new place). The
production feed for ven-1/2/3 is the Hometown site, published by the
`data_acquisition` project's `WeatherMqttPublisher`/`SrfWeatherToMqtt`
modules from SRF Meteo data — see that project's own docs for the publisher
side; this document covers the VEN (consumer) side and the wire contract
both sides implement.

Known gaps and deferred accuracy improvements are tracked in
`docs/reference/TECHNICAL_DEBTS.md` (R-52 through R-56), not repeated here.

## Architecture: MQTT pub/sub

VEN subscribes to a well-known MQTT topic (`<root>/weather/<site_id>/forecast`)
publishing a documented JSON schema. Any process that publishes to that topic
in the agreed schema counts as a "plugin" — it doesn't have to be Rust, doesn't
have to be started or supervised by VEN, and doesn't have to be a single
well-defined artifact (a Node-RED flow, a Python cron job, or a local weather
station's own MQTT firmware all qualify equally).

This decouples VEN from any single supplier's transport, auth model, or
release cadence:

- **Maximum decoupling** — VEN never spawns, restarts, or version-matches a
  plugin process. It only needs a topic name and a schema.
- **Naturally push-based**, fitting weather data well — irradiance and
  temperature changes are event-like on the timescale VEN cares about
  (hourly), not something worth a tight polling loop.
- **Retained messages** — the broker (Mosquitto) keeps the last message on a
  topic, so a VEN instance that starts up or reconnects gets the last known
  forecast immediately.
- **Multiple plugins coexist** on different topics/sites without any VEN-side
  code change.
- **Reuses existing infrastructure** — the same Mosquitto broker and
  `paho-mqtt`/`rumqttc` publish/subscribe pattern already used elsewhere in
  this project's deployment.

### The in-process seam

Whatever arrives over MQTT lands behind a single Rust port, so `services/`
and `controller/` never touch MQTT, JSON, or any supplier detail directly —
the same seam pattern used for `SolverPort` and `VtnPort`
(trait in `controller/`, concrete adapter in infra, wired at the composition
root):

```rust
// controller/weather_port.rs
#[async_trait]
pub trait WeatherForecastPort: Send + Sync {
    /// Latest known forecast. Never blocks on network I/O — reads a cached
    /// snapshot, kept fresh by a background task that owns the MQTT
    /// subscription and writes into a shared `tokio::sync::watch` channel
    /// on every inbound message.
    async fn latest(&self) -> Option<WeatherForecast>;
}
```

`services::forecast` and the planner call only `latest()` — they are
unaware of MQTT entirely. A second transport (e.g. a supplier that only
offers a polling REST API) would be a second adapter behind the same trait.

### Held still by a fleet experiment

A frozen advisor run (UC 16) pins the steered VENs' forecast inputs: the BFF publishes
`command/forecast_pin`, and the VEN holds the weather forecast and the lab-forecaster's series it has
at that moment (`entities::forecast_pin::ForecastPin`). Every reader still goes through the same two
accessors, the `PinnedWeather` port (`controller/weather_port.rs`, the port the composition root hands
out) and `AppState::received_forecasts`, so the planner, the simulator's PV and the Weather page all
use the held copy. A held input keeps the values from pin time and takes its freshness from the live
feed: the held weather carries the newest live `fetched_at`, a held series the newest live
`valid_until`. A healthy source therefore keeps a pinned VEN planning on the held forecast, and a source
that dies still goes stale as it would without the pin. `is_alive` stays the live source's. The pin
ends at its `until`, on withdrawal, or with the VEN process (a pin from before a restart is not
re-applied). The Weather page shows "Pinned by the fleet until …". Simulated usage needs no pin: base
load and EV trips are drawn from a seed per day (`assets/base_load.rs`, `assets/ev_schedule.rs`).

## Rust data structures

```rust
// entities/weather.rs — pure data, no I/O, no crate::profile import
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SkyCondition {
    Clear, MostlyClear, PartlyCloudy, Overcast, Fog, Rain, Sleet, Snow,
    Thunderstorm, Unknown, // adapter couldn't map its supplier's code — never silently guess
}

pub struct WeatherForecastSample {
    pub valid_at: DateTime<Utc>,   // hour this sample is *for*
    pub age_h: u32,                // 0 = fact; 1..=N = hours ahead
    pub temperature_c: f64,
    pub ghi_w_m2: f64,             // Global Horizontal Irradiance, unprojected
    pub wind_speed_kmh: Option<f64>,
    pub rain_prob_pct: Option<f64>,
    pub new_snowfall_cm: Option<f64>,
    pub sky_condition: Option<SkyCondition>,
    pub irradiance_variability: Option<f64>, // 0 = uniform sky, 1 = maximally broken
}

pub struct WeatherForecast {
    pub source_id: String,   // e.g. "srf_meteo"
    pub location: GeoPosition,
    pub fetched_at: DateTime<Utc>,
    pub samples: Vec<WeatherForecastSample>, // ascending by valid_at
}

pub struct GeoPosition { pub latitude_deg: f64, pub longitude_deg: f64 }
```

`WeatherForecast::is_fresh(now, max_age)` implements the staleness policy: a
cached forecast older than `max_age` (2 hours by default — a starting value,
tune once real forecast-accuracy data exists) is rejected for planning
purposes and the planner falls back to the sin model.

## The PV model

A model is named by its fit: the date the constants were fitted, `pv-2026-12-27` for the live one
(`-b`, `-c`… for a second fit on one day). The name is the `fit` of the array's `weather:` block in the
VEN profile, the defaults' fit (`lab_forecast::pv_profile::DEFAULT_FIT`) for a block without one, and the
`model_version` of every series the array produces; the formula is the same for every fit.

The weather feed's `ghi_w_m2` is Global Horizontal Irradiance: what a flat sensor measures, as the mean
over one hour. The PV model turns one such hour into the mean AC power of one array over that hour. It is
one function, `lab_forecast::pv_model::hour_ac_kw`, and every consumer calls it through
`solar::weather_pv_forecast_series` (list below). Its constants were fitted to 2.5 years of SRF forecasts
and the lab's measured inverter output by `experiments/pv_fit` (README there), which evaluates this same
function through the binary `pv_model_eval`, so what is fitted is what runs. Tests:
`lab-forecast/src/pv_model_tests.rs`, `pv_profile.rs`, `solar.rs`, `far_pv.rs`.

### Three inputs, and what each decides

| Input | Comes from | Decides | Changes |
|---|---|---|---|
| Sun position | the forecast message's `location` and each hour's time | where the sun is in each of the hour's 12 points | every forecast |
| Weather of the hour | the message's samples: `ghi_w_m2`, `temperature_c`, `wind_speed_kmh`, `sky_condition` | how much light arrives, its direct share, the panels' temperature | every forecast |
| Array constants | the PV asset's `weather:` block in the VEN profile | how this roof turns the light into power: tilt, azimuth, gain, the direct-share curve and shares per sky, the sky diffuse factor, the temperature coefficient, the horizon band, the near obstacles | only when a refit is committed |

The profile carries no coordinates: the sun is placed at the forecast's own location. The fit decides
the third group, and only for the position and the weather supplier it was fitted with; the location
guard below says when the forecast's position no longer matches.

### The chain, step by step

A sample stamped `valid_at` holds the means over `[valid_at, valid_at + 1 h)` (SRF stamps the hour start;
checked against the measured output in `experiments/pv_fit`). For that hour:

1. **The hour's clear sky** (`solar::hour_clear_sky`): the sun at the middles of 12 five-minute steps,
   and at each the clear-sky direct normal irradiance `DNI = 1361 · exp(−0.21 · air mass)` and diffuse
   `DHI`; their hour means give the clear-sky GHI and the clear-sky direct light on the horizontal. The
   far PV series uses the same function for its clear-sky index.
2. **The clear-sky index** `kt = GHI / mean clear-sky GHI`, clamped to 0..1.5 (0 when the clear sky is
   below 5 W/m²).
3. **The direct share** of the GHI: `share = s[sky] / (1 + exp(−(kt − kt_mid) / kt_width))`, where
   `s[sky]` is `direct_share` of the hour's `sky_condition` (clear, mostly_clear, partly_cloudy,
   overcast, rain with thunderstorm; everything else and a missing condition use `other`). Direct
   horizontal light = `min(GHI · share, 1.2 · mean clear-sky direct horizontal)`; the rest is diffuse.
4. **Onto the panel**, at each of the 12 points with the sun above the horizon: the direct light follows
   the clear-sky DNI's course through the hour, times `cos(angle of incidence)`, the glass's incidence
   modifier (ASHRAE, b0 = 0.05) and the share of the field the horizon leaves sunlit; the diffuse light
   adds `diffuse · sky_diffuse_factor · (1 + cos tilt) / 2`, the ground `GHI · albedo · (1 − cos tilt) / 2`.
5. **The horizon** (optional `horizon:` block): per 5° of azimuth from north, the lowest and the highest
   obstacle elevation over the panel field. The sun below the lower line shades the direct light fully,
   above the upper not at all, linearly between. Inside the `near_obstacles` sector (trees, houses) the
   shaded part still passes `τ(day) = τ_winter + (τ_summer − τ_winter) · (0.5 − 0.5 cos(2π (day − 15) / 365.25))`,
   so leaves count in summer. Without the block the horizon is flat.
6. **Cell temperature** (Faiman): `T_cell = T_air + POA / (25 + 6.84 · wind m/s)`; a sample without wind
   counts 1 m/s.
7. **Power** at each point: `rated_kwp · performance_ratio / 1000 · POA · (1 + temp_coeff_pct_per_c / 100 · (T_cell − 25))`,
   capped at `ac_limit_kw`; the hour's value is the mean of the 12 points.
8. **Snow** overrides last: a covered array delivers `covered_output_fraction` of it (see below).

### A worked hour

ven-1's fitted block (`VEN/profiles/ven-1.yaml`) at the repo's placeholder position, 15 December, the hour
from 12:00 UTC: the sun moves from about 189° to 202° azimuth, from 19.5° down to 17° elevation. The forecast says
partly cloudy, GHI 300 W/m², 2 °C, wind 7.2 km/h. Computed by `pv_model_eval`:

| What changes | kW for the hour | What it shows |
|---|---|---|
| the hour as forecast | 3.43 | |
| `sky_condition` overcast instead | 2.68 | the same light, but less of it direct: a west roof gains less |
| `sky_condition` clear instead | 3.68 | more of it direct |
| 20 °C instead of 2 °C | 3.26 | the warmer cell loses ~5 % |
| without the `horizon:` block | 3.43 | the sun is above the terrain to the south-south-west: no shading |
| the hour from 14:00 UTC, clear, 120 W/m² | 1.13 (2.0 without the horizon) | the sun (216–227°, 12° down to 5°) sinks behind the hills in the south-west during the hour |
| the hour from 09:00 UTC, clear, 150 W/m² | 0.24 (0.59 without the horizon) | the morning sun (146–159°, 13–17°) is behind the near obstacles, which pass 31 % in winter |

The three inputs each move the result: the sun's position (from the forecast's location and the hour)
sets the geometry and the horizon, the weather sets the light and its direct share, the array constants
turn both into power.

### Parameters and defaults

Only `tilt_deg`, `azimuth_deg` and `rated_kwp` are required. Every other constant has a default
(`lab-forecast/src/pv_profile.rs`): ven-1's values fitted at the lab site in 2026-12 (its `performance_ratio` also
holds what the fitted model does not separate out, such as the tilt's sky view; the defaults belong together). For an array that was
never fitted they are an assumption, not a measurement; the Weather page marks each constant that is a
default. Unknown fields are refused, so a retired one fails loading with its name (`noct_c`,
`latitude_deg`, `longitude_deg`).

| Field | Default | Meaning |
|---|---|---|
| `performance_ratio` | 0.7384 | system losses (inverter, wiring, soiling) on top of the nameplate |
| `temp_coeff_pct_per_c` | −0.2801 | power change per °C of cell temperature above 25 °C |
| `ac_limit_kw` | none | inverter cap |
| `sky_diffuse_factor` | 0.7911 | share of the diffuse light the tilted panel sees, beyond the sky view factor |
| `albedo` | 0.2 | ground reflectance |
| `kt_mid`, `kt_width` | 0.4173, 0.0719 | where and how steeply the direct share switches with the clear-sky index |
| `direct_share` | clear 1.0, mostly_clear 0.9274, partly_cloudy 0.6805, overcast 0.109, rain 0.0, other 0.0769 | the direct share's ceiling per sky condition |
| `horizon` | flat | `low_deg`, `high_deg` (72 values each, 5° bands from north), optional `near_obstacles` (`from_azimuth_deg`, `to_azimuth_deg`, `transmittance_summer`, `transmittance_winter`) |
| `snowfall_trigger_cm`, `clear_threshold_c`, `covered_output_fraction` | 0.2, 1.5, 0.0 | the snow-cover model below |

### Location guard

The constants are fitted for one position. The host's gitignored `VEN/.env` names it
(`PV_FIT_REFERENCE_LAT_DEG`, `PV_FIT_REFERENCE_LON_DEG`; `model_a.py` prints both after a fit; never in a
repo file). `pv_model::location_guard` compares the forecast's location with it: `no_reference` without
the values, `within` up to 1 km, `moved` beyond. The forecast is computed in every case. The VEN's
`GET /weather` (`location_guard`) and the Weather page show the state; the lab-forecaster reports it in its
status message and logs each change of state, `moved` as a warning. On `moved`: refit for the new
position, or find out why the weather feed's location changed.

### Who calls it

`solar::weather_pv_forecast_series` is the one translation of a `WeatherForecast` into PV output and
`fresh_weather_pv_series` the one staleness gate on it, so no consumer can silently diverge on what a
forecast implies:

1. **`GET /weather`** (read-only diagnostic, with each array's model card: `pv_model`).
2. **The planner's PV input**: the live `PvInverter` receives the gated series each tick
   (`tasks::sim_tick::feeds`) and plans with its own forecast (`uncurtailed_power_kw_at`), so the
   planner reads weather only through the PV (W3). The sim-inject pin `pv_plan_kw` still wins.
3. **The simulator's own PV ground truth** (`PvInverter::step_inner` via `SimState::tick`'s per-array
   feeds, `TickInputs::feeds` / `AssetTickFeeds::weather_pv_kw`, and its read-only preview counterpart
   `SimState::peek_pv`): everything derived from the sim tick (`/sim`, `/history/*`, the asset ledger,
   timeline charts) uses the weather-sourced value when a fresh forecast is available. Precedence is
   `pv_irradiance_override` (manual sim-inject) > `weather_pv_kw` > sin model; `tick()` and
   `peek_pv_kw()` are kept in lockstep by an equivalence test.
4. **The lab-forecaster** (`forecaster/src/engine.rs`) and the **far PV series** (`far_pv.rs`), see
   [forecast_publication.md](forecast_publication.md).

**Not modelled:** module degradation over years (~0.5 %/year, negligible for hourly planning), and the
chimney on one string (hourly data cannot resolve its few percent; see `experiments/pv_fit/README.md`).

## Sky condition and fluctuation

An hourly-average irradiance number is blind to a real distinction: an hour
of uniform thin overcast and an hour where the sun alternates with passing
clouds every few minutes can average to the same kWh, but produce wildly
different PV ramp rates. This matters for planning (battery/curtailment
margin, how much to trust a slot's forecast at face value).

`irradiance_variability` (0 = uniform sky all hour, either clear or overcast;
1 = maximally broken/alternating sky within the hour) carries this signal,
derived by each adapter from whatever sub-hourly proxy its supplier actually
exposes. The SRF Meteo adapter uses minutes of actual sunshine within the
hour (`SUN_MIN`, 0–60):

```
irradiance_variability = 1 − |2 × (SUN_MIN / 60) − 1|
```

peaked at `SUN_MIN=30` (genuinely alternating sky), zero at `SUN_MIN=0` or
`60` (uniformly overcast or clear, respectively). A supplier reporting
cloud-cover % instead applies the same peaked-at-50%-shape formula to that
percentage; a supplier with genuine minute-resolution irradiance can use the
actual coefficient of variation within the hour. `None` only when the
supplier gives no proxy for it at all — the consuming side then treats the
slot as maximum-uncertainty, never as stable.

`sky_condition` is likewise adapter-translated from the supplier's own
native icon/code into the shared `SkyCondition` vocabulary — each adapter
owns a small, private lookup table (e.g. `srf_symbol_to_sky_condition` in the
`data_acquisition` publisher), never embedded in the generic entity.

### How the planner uses it

`AssetForecast` (`entities/design_vocabulary.rs`) carries a `confidence: f64`
field; the weather-sourced PV forecast folds `irradiance_variability`
straight into it (`services/forecast.rs::slot_confidence`):

```
confidence = base_confidence(age_h) × (1.0 − irradiance_variability.unwrap_or(1.0))
```

— a slot flagged as maximally broken-sky gets a low-confidence PV forecast
without the planner needing to know anything about sunshine minutes, sky
icons, or the specific supplier.

## Snow cover — a stateful override, not a per-sample field

Snow is architecturally different from `sky_condition`/`irradiance_variability`:
those are independent facts about a single hour, but whether the panel is
producing at 14:00 depends on whether it snowed at 06:00 and hasn't melted
off yet — a running state carried forward across the forecast sequence, the
same shape as `AssetState`-style tick functions elsewhere in this codebase.

The model is near-binary, not a continuous melt curve: panels absorb more
solar heat than surrounding terrain and, once melting starts, the sheet
tends to slide off a tilted surface within an hour or two ("self-clearing").

```rust
// entities/pv_snow.rs
pub struct PvSnowParams {
    pub snowfall_trigger_cm: f64,     // e.g. 0.2 — new snowfall above this triggers full coverage
    pub clear_threshold_c: f64,       // e.g. 1.0-2.0 — temp above which a covered panel self-clears within the hour
    pub covered_output_fraction: f64, // usually 0.0
}

pub struct PvSnowState { pub covered: bool }

impl PvSnowState {
    pub fn step(self, params: &PvSnowParams, sample: &WeatherForecastSample) -> Self {
        let snowed = sample.new_snowfall_cm.unwrap_or(0.0) >= params.snowfall_trigger_cm;
        let melts = sample.temperature_c >= params.clear_threshold_c;
        Self { covered: snowed || (self.covered && !melts) }
    }
}

pub fn snow_coverage_trajectory(
    initial: PvSnowState,
    params: &PvSnowParams,
    samples: &[WeatherForecastSample],
) -> Vec<PvSnowState>;
```

`forecast_ac_kw` applies this as a final override, after the
transposition/temperature-derate math: while `covered`, output is forced to
`× covered_output_fraction` regardless of what the clear-sky/POA calculation
says.

**Starting state: the PV asset observes it.** `initial` (is the panel covered
*right now*) is owned by the PV asset, not guessed by the forecast. Each tick
`PvInverter::observe_snow` compares the live measurement
(`measured_power_kw`) with the snow-free output the weather predicts for this
instant (`WeatherPvForecastSlot::snow_free_ac_kw`, after any generation limit,
so a curtailed array is not read as a covered one), and `PvSnowState::observed`
decides:

- at most 15 % of the expectation, while the air is below `clear_threshold_c`
  → covered;
- at least 50 % → clear;
- in between, or when the expected output is under 10 % of the array's rating
  (night, heavy cloud) → no conclusion, the state stays;
- warm air (`>= clear_threshold_c`) melts a covered state even with no
  measurement, the same rule as `PvSnowState::step`.

The tick publishes the conclusion (`AppState::pv_snow_state`), and every
consumer that turns the forecast into a PV forecast passes it as
`initial_snow` to `weather_pv_forecast_series`: the sim tick's asset input,
the planner's weather fallback, the `/forecast` entry and `GET /weather`
(`pv_snow_covered_now`, shown on the VEN UI Weather page). Without a
measurement feed nothing is observed and the state stays at its default
(uncovered, the forecast-only fallback). Tests: `entities/pv_snow.rs`,
`assets/pv.rs` (`observe_snow_*`), `entities/solar.rs`, and the BDD scenario
"A PV array delivering nothing under a bright, sub-zero forecast is treated as
snow-covered" in `real_measurement_mqtt.feature` (skipped at night).

## Wire contract

Two topics — a data topic and a heartbeat topic — because an hourly-cadence
data topic alone cannot distinguish "no new forecast yet" from "the plugin
crashed an hour ago."

### Transport conventions (apply to every topic)

- **Encoding**: UTF-8 JSON, no BOM.
- **Timestamps**: RFC 3339 / ISO 8601, UTC only, always with an explicit `Z`
  suffix — never a numeric offset, never local time. A publisher whose raw
  source data carries a local-time offset (e.g. SRF's `+02:00`-style
  `local_date_time`) must convert to UTC before publishing; an unconverted
  offset is a silent off-by-one-hour bug during DST transitions, not a parse
  error the consuming side would ever catch.
- **Topic naming**: `<root>/weather/<site_id>/<subtopic>`, e.g.
  `openadr-lab/weather/hometown/forecast`. `<root>` and `site_id` are
  deployment-configurable (VEN's `WEATHER_MQTT_ROOT`/`WEATHER_MQTT_SITE_ID`
  env vars) so multiple sites/suppliers coexist on one broker without any
  VEN-side code change.
- **QoS**: 1 (at-least-once) on every topic.
- **Retained**: `true` on every topic — a VEN instance that (re)connects
  gets the last known state immediately.
- **Forward compatibility**: consumers ignore unknown JSON keys; producers
  never remove or repurpose a field without incrementing `schema_version`'s
  major component.
- **On fetch failure**: the plugin does not touch the retained `forecast`
  topic. Only publish `forecast` on a successful fetch; signal failure via
  the `status` topic instead.

### Topic 1 — `<root>/weather/<site_id>/forecast`

**Cadence**: once per successful fetch (hourly for an hourly-refresh
supplier like SRF Meteo); never faster than every 5 minutes even if the
publisher's own polling loop is tighter, since there is no planning benefit
to sub-5-minute weather-forecast updates.

**Schema** (JSON Schema, draft 2020-12):

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "title": "WeatherForecastMessage",
  "type": "object",
  "required": ["schema_version", "source_id", "location", "fetched_at", "samples"],
  "properties": {
    "schema_version": { "type": "string", "pattern": "^[0-9]+\\.[0-9]+\\.[0-9]+$", "examples": ["1.0.0"] },
    "source_id": { "type": "string", "minLength": 1, "description": "e.g. \"srf_meteo\"." },
    "location": {
      "type": "object",
      "required": ["latitude_deg", "longitude_deg"],
      "properties": {
        "latitude_deg":  { "type": "number", "minimum": -90,  "maximum": 90 },
        "longitude_deg": { "type": "number", "minimum": -180, "maximum": 180 }
      },
      "additionalProperties": false
    },
    "fetched_at": { "type": "string", "format": "date-time" },
    "samples": {
      "type": "array",
      "minItems": 1,
      "items": {
        "type": "object",
        "required": ["valid_at", "age_h", "temperature_c", "ghi_w_m2"],
        "properties": {
          "valid_at": { "type": "string", "format": "date-time" },
          "age_h": { "type": "integer", "minimum": 0, "maximum": 240 },
          "temperature_c":  { "type": "number", "minimum": -60, "maximum": 60 },
          "ghi_w_m2":       { "type": "number", "minimum": 0,   "maximum": 1500 },
          "wind_speed_kmh": { "type": "number", "minimum": 0,   "maximum": 300 },
          "rain_prob_pct":  { "type": "number", "minimum": 0,   "maximum": 100 },
          "new_snowfall_cm": { "type": "number", "minimum": 0,  "maximum": 200 },
          "sky_condition": {
            "type": "string",
            "enum": ["clear", "mostly_clear", "partly_cloudy", "overcast",
                     "fog", "rain", "sleet", "snow", "thunderstorm", "unknown"]
          },
          "irradiance_variability": { "type": "number", "minimum": 0, "maximum": 1 }
        },
        "additionalProperties": true
      }
    }
  },
  "additionalProperties": true
}
```

Example message:

```json
{
  "schema_version": "1.0.0",
  "source_id": "srf_meteo",
  "location": { "latitude_deg": 46.9480, "longitude_deg": 7.4474 },
  "fetched_at": "2026-07-19T05:54:48Z",
  "samples": [
    { "valid_at": "2026-07-19T05:00:00Z", "age_h": 0, "temperature_c": 15.0,
      "ghi_w_m2": 0.0, "wind_speed_kmh": 4.0, "rain_prob_pct": 10.0,
      "sky_condition": "clear", "irradiance_variability": 0.0 },
    { "valid_at": "2026-07-19T06:00:00Z", "age_h": 1, "temperature_c": 16.0,
      "ghi_w_m2": 97.0, "wind_speed_kmh": 4.0, "rain_prob_pct": 14.0,
      "sky_condition": "partly_cloudy", "irradiance_variability": 0.6 }
  ]
}
```

**Far forecast (`samples_3h`, schema 1.5.0, additive).** From the period that covers the end of the hourly `samples` (so
the two overlap by up to 2 h), the message carries SRF's three-hour forecast up to its last day (about 9 days):
`valid_at` (period start), `period_h` (3), `age_h`, and the catalogue names `temperature_C` (the value at the period end),
`irradiance_Wm2` (the mean over the period's last hour, equal to the hourly value at the same stamp), `sunshine_minh`, `snow_cmh`, `rain_mmh` (means per hour over
the period) and more. The hourly parse ignores it; `weather_wire::parse_three_hour_samples` reads it separately for the
forecaster's far PV series (`docs/architecture/forecast_publication.md`, "Far PV series"), with the same bounds as the
hourly samples, so a bad far forecast never costs the hourly one.

### Topic 2 — `<root>/weather/<site_id>/status`

Distinguishes "no new forecast due yet" (normal — an hourly-refresh supplier
has nothing new most of the time) from "the publisher process died."

**Cadence**: on every status change and unconditionally at least every 5
minutes. Registered as the MQTT client's Last Will and Testament at connect
time (payload matching `status: "offline"` below).

**Schema**:

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "title": "WeatherStatusMessage",
  "type": "object",
  "required": ["schema_version", "source_id", "ts", "status"],
  "properties": {
    "schema_version": { "type": "string", "pattern": "^[0-9]+\\.[0-9]+\\.[0-9]+$" },
    "source_id": { "type": "string", "minLength": 1 },
    "ts": { "type": "string", "format": "date-time" },
    "status": {
      "type": "string",
      "enum": ["ok", "stale", "error", "offline"],
      "description": "ok = last fetch succeeded within cadence. stale = alive but upstream hasn't returned fresh data. error = last fetch attempt failed. offline = LWT payload."
    },
    "last_successful_fetch_at": { "type": "string", "format": "date-time" },
    "consecutive_failures": { "type": "integer", "minimum": 0 },
    "message": { "type": "string", "description": "Optional free-text detail. Never parsed programmatically." }
  },
  "additionalProperties": true
}
```

Example:

```json
{ "schema_version": "1.0.0", "source_id": "srf_meteo", "ts": "2026-07-19T06:05:00Z",
  "status": "ok", "last_successful_fetch_at": "2026-07-19T05:54:48Z", "consecutive_failures": 0 }
```

### Summary table

| Topic | Cadence | Retained | QoS | LWT |
|---|---|---|---|---|
| `.../forecast` | on every successful fetch; ≥5 min apart; skip entirely on fetch failure | yes | 1 | no |
| `.../status` | on every status change, and unconditionally ≥ every 5 min | yes | 1 | yes, payload `status:"offline"` |

## The PV forecast can also arrive ready-made

The PV series derived from this feed is also published by the lab-forecaster container as a retained MQTT message, and a VEN
configured for it plans on that series while it is fresh and on its own derivation otherwise; the physics is the same
function either way. See [forecast_publication.md](forecast_publication.md).

## VEN-side config

Broker host/port, `<root>` prefix, and `site_id` are env-var-driven
(`VEN/docker-compose.yml`, the PV asset's `weather:` block in `VEN/profiles/ven-{1,2,3}.yaml`),
following the same pattern used for the VTN adapter's config. `GET /weather` returns `derived` as
one series per array, keyed by asset id, and the VEN UI's Weather tab shows a panel per array.

## VEN UI surface

`GET /weather` (raw feed, derived per-slot PV forecast, each array's PV model card and the location
guard) and the VEN UI Weather tab (`WeatherRawPanel`, `WeatherDerivedPanel`, `PvModelPanel`,
`LocationGuardAlert` in `VEN/ui/src/components/weather/`) satisfy the project's `ui-transparency` rule for
this feature.

## Multi-source fusion

Not supported: if more than one weather feed is ever configured for the same
site, VEN does not currently pick, prefer-freshest, or blend between them —
out of scope until a driving use case exists.

## Site id and host configuration

The compose files take the site id from `SITE_ID` (default `hometown`), the
profile directory from `PROFILES_DIR` (default `./profiles`) and the location guard's reference from
`PV_FIT_REFERENCE_LAT_DEG` / `PV_FIT_REFERENCE_LON_DEG` (default: none). Set them in the
gitignored `VEN/.env` on the host (`VEN/.env.example` explains each).

The external weather publisher (data acquisition, outside this repository) must
publish to `<root>/weather/<site>/forecast` with the same `<site>` as `SITE_ID`.
On a mismatch the VEN silently falls back to its own forecast.

Deploy rule: before deploying to Node1, check that the host `VEN/.env` sets
`SITE_ID` to the real id and the two guard values and that `docker compose config` shows it in every
`*_MQTT_SITE_ID`, `FORECASTER_SITE_ID` and the producer id.
