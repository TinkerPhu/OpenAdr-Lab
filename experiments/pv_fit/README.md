# PV fit: learning the PV forecast from the past

Fits the constants of the running PV model (`lab-forecast/src/pv_model.rs`; the live fit is `pv-2026-12-27`,
docs/architecture/weather_forecast.md "The PV model") to 2.5 years of SRF forecasts and the measured
inverter output. The model is evaluated through the binary `pv_model_eval` (`rust_model.py`), so what
is fitted is exactly what the forecaster and the VEN run. Nothing here changes the live forecast: new
constants go live only when their `weather:` block is committed to the profile ("Refit and go live").

## Data

`extract.sh <config>` reads InfluxDB one UTC day per query (hourly means computed on the server,
stamped at the hour start; the forecast grid with every lead `age_h` 0..48) into
`<OUT>/<name>_<day>.csv`. Bucket, tag and filter names are site-specific and live only in the
config (`extract.env.example` shows the shape; the real one is kept outside the repo, for example
`experiments/results/pv_fit/extract.env`, which is gitignored). A rerun fetches only new days.
Copy the CSVs to `experiments/results/pv_fit/raw/`.

The site position is read from `experiments/results/pv_fit/site.json`
(`{"latitude_deg": …, "longitude_deg": …}`, the `location` of the weather message; gitignored).
`horizon.py` turns a terrain/surface mesh into `horizon_swisstopo.csv`, the obstacle elevation per
azimuth for 9 points on the panel field; `horizon.band_from_csv` reduces it to the model's band (lowest
and highest elevation per 5 deg).

The fitter sends each historic hour's raw SRF `symbol_id`; the Rust side maps it to the sky condition
with the repo's one copy of the weather publisher's table (`lab-forecast/src/srf_symbol.rs`; the source
is `SrfWeatherToMqtt.py` in the data acquisition project), the same table the PV transform uses. A code
outside it is `unknown`, as the publisher sends it. If the publisher's table changes, change that file.

## Scripts

Run from this directory with the packages in `requirements.txt`
(`python -m venv ../results/pv_fit/.venv`, then `pip install -r requirements.txt`).

The binary first (the crate has no C dependencies, but native Windows cargo needs the MSVC linker;
without it build in WSL and point `PV_MODEL_EVAL` at it):

    cargo build --release --manifest-path lab-forecast/Cargo.toml --bin pv_model_eval
    # Windows without MSVC, from the repo root in WSL:  cargo build --release ... (same command)
    # then on Windows: set PV_MODEL_EVAL=wsl /mnt/c/<repo>/lab-forecast/target/release/pv_model_eval

| Script | Question | Output (`experiments/results/pv_fit/`) |
|---|---|---|
| `model_a.py` | The model's constants, fitted, scored month by month against the committed ones | `model_a_fit.txt`, `model_a_params.json`, `model_a_validation.csv` |
| `lead_check.py` | How does skill fall with the forecast lead? | `lead_check.txt` |

Validation is forward-chaining by month: each test month is predicted by constants fitted only on the
12 months before it (`TRAIN_MONTHS`), and also by the committed constants (ven-1's profile), so drift
shows.

## Model A

The model is the running one (weather_forecast.md, "The chain, step by step"). Fitted: performance
ratio, tilt, temperature coefficient, sky diffuse factor, the direct-share curve (`kt_mid`,
`kt_width`) and its ceiling per sky condition, the near obstacles' summer and winter transmittance.
Fixed, not fitted: the azimuth (265.73 deg, the roof face from the house geometry; a free fit gives
the same skill), the rating (14.1 kWp), the albedo (0.2), the near-obstacle sector (60-200 deg), the
AC limit (none: the best hourly mean is 10.3 kW), and no chimney term (hourly data cannot resolve it).

## Refit and go live

A refit is manual: fit, review, commit. Suggested after a supplier change, a change on the roof, or
when the committed constants' monthly score drifts.

A refit is required, not suggested, when the model's equations change (`lab-forecast/src/pv_model.rs`
and what it calls). A fit's constants are valid only for the equations they were fitted on, and its
name (`fit: pv-<date>`) says when they were fitted, not which equations they belong to.
`pv_model_tests.rs::the_default_fit_still_gives_the_output_it_was_fitted_with` pins the model's output
for the default constants, so an equations change fails it. Refit, give the new constants a new fit
name, update `DEFAULT_*` and `DEFAULT_FIT` in `pv_profile.rs` and the pinned values together.

1. **Extract** the new days: `extract.sh <config>` (one UTC day per query, 2 s apart; not between
   04:25 and 07:35 local, when the database is busy), and copy the CSVs to `results/pv_fit/raw/`.
2. **Fit**: build the binary (above), then `python model_a.py | tee ../results/pv_fit/model_a.log`. It
   prints each test month with the refit's and the committed constants' MAE and bias, the weighted
   totals, ven-1's `weather:` block fitted on the last 12 months, and the two location-guard values.
   The block names the fit by the day it ran, `fit: pv-YYYY-MM-DD`. It is the `model_version` of
   every series the array produces, so a refit is told apart by its name; for a second fit committed
   on the same day, change it to `pv-YYYY-MM-DD-b` (`-c`, … after that). The profile refuses any
   other form.
3. **Decide.** Do not commit when
   - the refit's validation MAE is not better than the committed constants' (a refit must earn its
     place), or the bias grows beyond about ±100 W;
   - the last 12 months contain outage weeks or snow weeks the filters did not catch (look for months
     with few hours or a large negative bias in `model_a_validation.csv`);
   - a constant sits on its bound in `PARAMS` (the fit is pushing against an assumption; look first);
   - the training data mix two supplier products (as SRF's 2026-01 shift): wait until 12 months of the
     new one exist.
4. **Commit** the printed block into `VEN/profiles/ven-1.yaml` (the `weather:` block of the `pv`
   asset) on a branch, and hand it to CI. When the defaults should follow the new fit as well (they
   are ven-1's constants), change the `DEFAULT_*` constants and `DEFAULT_FIT` in
   `lab-forecast/src/pv_profile.rs` in the same commit. The profile is in the repo: it carries constants, never a
   position.
5. **Set the guard's reference** on each host: the two printed `PV_FIT_REFERENCE_*` lines go into
   `VEN/.env` on Node1 and Node2 (gitignored). Never into a file in the repo, a commit message or an
   issue: they are the real site position.
6. **Deploy** (the forecaster and the VENs), then open the Weather page: the model card shows the new
   constants without "default" chips, the guard is green ("within"). The manual's "Checking the PV
   model" (docs/use-cases/HEMS-USE-CASE-OBSERVATION-MANUAL.md) explains the card.

## Findings (run 2026-12-27, data 2024-06-25 .. 2026-12-26)

- **Time base.** SRF's `_time` is the hour start and its irradiance the hour mean: the clear-sky
  match is best with no shift and twice as bad 30 min off. Evaluating the sun over the hour instead of
  at its start lowered the old model's error by 8 %; the model averages 12 points per hour.
- **Fit pv-2026-12-27 through the Rust model** (19 test months, 5579 daylight hours, forward-chained):
  hourly MAE 665 W, RMSE 984 W, bias +86 W, daily energy MAE 4.5 kWh. The same hours with the
  constants committed before the refit (the same model with ven-1's old block, PR 0.84 and defaults):
  814 W, 1129 W, +388 W, 6.5 kWh. The model before this one scored 816 W. The earlier Python
  prototype of the same chain (Ineichen clear sky, 9 field points instead of the band) reached
  654 W: the Rust chain's own clear sky and the 5-deg band together cost 1.7 %.
- **The direct share** follows the clear-sky index with a steep switch around kt 0.42 (width 0.07);
  its ceiling is 1 under clear and mostly-clear skies, 0.68 partly cloudy, 0.11 overcast and 0 in
  rain. Since SRF's API V2 (2026-11-25) the hourly sunshine minutes are about 0, so the model does
  not use them.
- **Fitted on the last 12 months** (ven-1's block): tilt 18.7 deg, performance ratio 0.74 at
  14.1 kWp (it also carries what the model does not separate, such as the sky view), temperature
  coefficient -0.28 %/K, sky diffuse factor 0.79; the near south-east obstacles pass 31 % of the
  direct light in winter and 0 % in summer. Several constants sit on their physical bounds (0 or 1);
  `other` (fog, snow, sleet and unknown symbols, about 60 hours) is 0.08 and the least certain.
- **Unknown symbols.** 51 daylight hours carry SRF codes outside the publisher's table (23, 26, 27,
  11); they count as `unknown`, as the publisher sends them.
- **A residual model** (LightGBM on the prototype's residual, removed since) gained 21 W MAE but grew
  the bias: the remaining error is the forecast input's own noise, not missing physics.
- **Lead time** (`lead_check.py`, fitted on the 12 months before 2026, run on the 2026 forecasts
  with SRF's own temperature): the MAE grows only from 676 W (lead 0) to 711 W (37-48 h), the bias
  stays +180..195 W (the 2026 product shift, which the rolling window follows in operation). A gain per
  lead band fitted on 2025 makes 2026 worse at every lead: no lead calibration.
- **Measured temperature** changes nothing measurable; SRF's hour-0 temperature reads about
  1.1 degC colder than the two outside sensors.
- **SRF's irradiance product shifted around 2026-01.** For hours with 6-30 sunshine minutes its
  clear-sky index rose from about 0.62 to 0.78, while the measured PV in those hours rose about
  10 %. The panels' clear-sky envelope (95th percentile of PV over clear-sky POA, per month) is flat
  from 2025 to 2026, so the system did not lose output. Hence the rolling 12-month window: it beats
  all history (2026 MAE 650 vs 660 W, bias +110 vs +172 W) and a 6-month window (666 W).
