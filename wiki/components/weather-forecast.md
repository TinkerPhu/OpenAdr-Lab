---
title: Weather Forecast and the PV / Base-Load Forecasts
type: component
created: 2026-07-28
updated: 2027-01-01
synced_commit: ee75a03d
sources: [docs/architecture/weather_forecast.md, docs/architecture/forecast_publication.md, lab-forecast/src/, forecaster/src/, VEN/src/forecast_feed.rs, VEN/src/tasks/sim_tick/feeds.rs, VEN/src/weather.rs, VEN/src/entities/weather.rs, VEN/src/entities/solar.rs, VEN/src/entities/pv_snow.rs, VEN/src/controller/weather_port.rs, VEN/src/routes/weather.rs, VEN/src/profile/weather_pv.rs, VEN/src/services/forecast.rs, VEN/ui/src/pages/Weather.tsx, VEN/src/services/test_support/mock_weather_port.rs, experiments/pv_fit/]
tags: [weather, pv, forecast, mqtt, ven, forecaster]
---

# Weather Forecast and the PV / Base-Load Forecasts

An external weather forecast arrives over MQTT (topic `<root>/weather/<site_id>/forecast`, retained
JSON) and is turned into a PV generation forecast per array; a learned base-load forecast sits beside
it. Since November 2026 both are published by a container of their own, **lab-forecaster**, and the VEN
reads them, keeping its in-process computation as the fallback. Full detail:
`docs/architecture/weather_forecast.md` (the PV model, sky condition, snow, the weather wire) and
`docs/architecture/forecast_publication.md` (the forecaster, its topics, how the VEN reads them). This
page covers how the pieces connect and what changed; it sits beside the
[[ven-hexagonal-architecture]] and the [[milp-planner]], which plans with the result.

## One crate, two runners

The physics lives once, in `lab-forecast/` (`solar`, `pv_model`, `pv_profile`, `pv_snow`,
`base_load_learner`, the payload and its validator `ForecastPayload::parse`); it reads no clock, socket
or file. Two processes call it:

- **The forecaster** (`forecaster/src/`, compose service `lab-forecaster`) reads the same VEN profile
  for the array geometry, subscribes to the weather and the site measurement, and publishes retained
  series under `<root>/forecast/<site>/`: `pv/<array_id>/power_kw`, `pv/total/power_kw`, a far PV series
  in 3 h steps after the hourly one (`pv_far/total/power_kw`, from the weather's `samples_3h`),
  `base_load/power_kw` (48 h) and a `status` with input ages, snow state and the location guard. One
  producer per site: a second container refuses to start while another's status is live.
- **The VEN** (`VEN/src/forecast_feed.rs`, when `FORECAST_MQTT_HOST` is set; ven-1 on Node1) keeps
  the latest valid payload per series in `state.received_forecasts`. Each tick
  `tasks/sim_tick/feeds.rs::resolve_weather_pv_for_tick` asks `lab_forecast::received_pv::choose_pv_series`:
  the received series while fresh, else its own weather computation. Either way the slots enter the PV
  asset as an injected parameter (`TickOverrides.pv_weather_forecast`), so the asset stays the only
  interpreter of its forecast ([[asset-layer]]); the base-load series enters the base-load asset the same
  way. `VEN/src/entities/solar.rs` is now a re-export of `lab_forecast::solar`.

The forecaster also answers **PV transform** requests (`<root>/forecast/<site>/pv_transform/request`,
reply to the topic the request names): weather hours a caller sends, turned into PV by the live model
(`lab-forecast/src/pv_transform.rs`, 063). This lets the home project ask "what would this weather give"
without its own copy of the model.

## The PV model: pv-weather-2, fitted

The old model (pv-weather-1: transposition of the GHI with an isotropic sky, no horizon) was replaced
in 062-pv-weather-2 (2026-12) by **model A**, fitted to 2.5 years of SRF forecasts and the lab's measured
inverter output in `experiments/pv_fit` (GB-72). Per hour it places the sun at 12 five-minute points,
derives the clear-sky index, splits the GHI into a direct share (a logistic curve of the index, capped
per `sky_condition`) and diffuse light, shades the direct light by the terrain **horizon** (with a
seasonal transmittance for near trees and houses), adds the sky and ground diffuse, and applies Faiman
cell temperature and the array's gain and temperature coefficient. It is one function,
`lab_forecast::pv_model::hour_ac_kw`, and the fit calls that same function through the `pv_model_eval`
binary, so what is fitted is what runs (docs/architecture/weather_forecast.md "The PV model").

- **Constants live in the VEN profile**, in each PV array's `weather:` block; only tilt, azimuth and
  `rated_kwp` are required, everything else has a default from ven-1's fit
  (`lab-forecast/src/pv_profile.rs`). An array that was never fitted runs on those defaults, and the VEN
  UI's Weather page marks each constant that is a default. Refits are manual.
- **A model is named by its fit** (066): `pv-2026-12-27` is the live one; the name is the array's `fit`,
  and the `model_version` of every series it produces, so a forecast-accuracy sample names the model it
  came from (`forecast_accuracy_samples.model_version`, history schema v13). A test pins the fit's name
  against an equations change.
- **Location guard**: the constants hold for the position they were fitted at. The host's gitignored
  `.env` names that position; `pv_model::location_guard` compares it with the forecast's location
  (`no_reference`, `within` 1 km, `moved`) and the VEN's `GET /weather`, the Weather page and the
  forecaster's status show the state. The forecast is computed in every case.

## Consumers

Weather reaches PV through one gate, `solar::fresh_weather_pv_series`, evaluated **per PV array**:

- **Planner input**: each PV plans with its own forecast (`uncurtailed_power_kw_at`), so the planner reads
  weather only through the PV asset; the sim-inject pin `pv_plan_kw` still wins. See [[milp-planner]].
- **Simulator ground truth**: the array's `weather_power_kw`, used by `step_inner` in place of the sin
  model; precedence manual sim-inject override > **measured** > weather > sin model
  ([[real-measurement-mqtt]]). A released manual override fades with the one default smoothing constant
  (R-158), and the planner's preview sees the same fade (fix/planner-sees-sim-overrides).
- **API**: `GET /weather` carries each array's model card and `forecast_sources` (source in use per
  series, `model_version`, age, refusal reason); the VEN UI Weather page shows them
  (`ForecastSourcePanel`), per the `ui-transparency` rule.

`services/forecast.rs::slot_confidence` decays confidence linearly to a 0.2 floor at 48 h age, a
starting default, not yet tuned against the accuracy samples.

## Source liveness

`MqttWeatherAdapter::is_alive()` is exposed through `WeatherForecastPort` (all implementors, including the test
mock) as `source_alive` on `GET /weather`, distinct from `is_fresh`: transport health versus content age — a
broker connection can be up with a stale retained message, or the reverse. The VEN UI Weather page shows it as
a chip (`ui-transparency`). `weather_forecast.feature` pins it with a status-topic heartbeat scenario.

## Known deferred gaps

Module degradation over years is not modelled. The snow-cover model's starting state is observed by the
PV asset from its own output against the weather (R-55); the forecaster owns the snow state for the
series it publishes, and the VEN keeps its own only for its fallback (duplicated state, one function;
docs/architecture/forecast_publication.md "Decisions"). A warm start of the base-load learner from older
measurements is GB-71. `docs/reference/TECHNICAL_DEBTS.md` R-54: the Mosquitto broker accepts anonymous
publishes on its plaintext listener (acceptable on the trusted lab LAN).

## E2E fixture

`weather_forecast.feature`'s `_sample_forecast_message` publishes 24 hourly samples, not one: with real
solar-position transposition against the site's coordinates a single sample could land after sunset and zero
every slot's `forecast_ac_kw`, so the "non-zero, weather-influenced PV forecast" assertion
(`tests/features/steps/weather_forecast_steps.py`) needs guaranteed daytime coverage inside the plan horizon
whatever the wall-clock time of the run.

## Relationship to the deviation arbiter

The weather forecast closes the "plan doesn't model PV" precondition [[deviation-arbiter]]'s
design once depended on — the plan's marginal-cost duals (`docs/architecture/ven_milp_planner.md`
§9) are only meaningful once PV forecast error stops dominating the deviation signal. Whether the
forecast measurably reduces PV-driven deviation/absorption events is still an open, unquantified
question.
