# PV fit: learning the PV forecast from the past

Fits a physical PV model to 2.5 years of SRF forecasts and the measured inverter output, and
scores it against the live forecaster's model (`pv-weather-1`, `lab-forecast` `solar.rs`). It is an
offline experiment: nothing here changes the live forecast. A fitted model goes live as a new
forecaster model version only by a decision recorded in the journal.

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
azimuth for 9 points on the panel field.

## Scripts

Run from this directory with the packages in `requirements.txt`
(`python -m venv ../results/pv_fit/.venv`, then `pip install -r requirements.txt`).

| Script | Question | Output (`experiments/results/pv_fit/`) |
|---|---|---|
| `timing_check.py` | Which instant does an hourly SRF value belong to? | `timing_check.txt` |
| `model_a.py` | Physical chain with fitted constants, scored month by month | `model_a_fit.txt`, `model_a_params.csv`, `model_a_validation.csv` |
| `model_b.py` | Does a LightGBM model on A's residual add skill? | `model_b_fit.txt`, `model_b_validation.csv` |
| `lead_check.py` | How does skill fall with the forecast lead? | `lead_check.txt` |

Validation is forward-chaining by month: each test month is predicted by a model fitted only on the
12 months before it (`TRAIN_MONTHS`). The baseline is the live model's shape (clear-sky index times
clear-sky plane-of-array irradiance, sun at the hour start, 14.4 kWp x 0.84).

## Model A

Per SRF hour, on 12 five-minute sub-steps: clear-sky sun (Ineichen); the hour's direct share from
the sunshine minutes, scaled per weather-symbol group; the direct light on the plane through the
terrain horizon (the near south-east obstacles let a seasonal share through); diffuse light with a
fitted sky factor; cell temperature (Faiman) with a fitted temperature coefficient; the hour mean of
the sub-step power. Fixed, not fitted: the azimuth (265.73 deg, the roof face from the house
geometry; a free fit gives the same skill), the AC limit (never reached: the best hourly mean is
10.3 kW), and no chimney term (hourly data cannot resolve it).

## Findings (run 2026-12-27, data 2024-06-25 .. 2026-12-26)

- **Time base.** SRF's `_time` is the hour start and its irradiance the hour mean: the clear-sky
  match is best with no shift and twice as bad 30 min off. Evaluating the sun as the hour average
  instead of at the hour start lowers the live model's error by 8 % (mid-hour gives most of it).
  This answers GB-72.
- **Model A vs live** (19 test months, 5579 daylight hours): hourly MAE 647 W vs 816 W (-21 %),
  RMSE 976 vs 1140 W, bias +52 vs +381 W, daily energy MAE 4.4 vs 6.0 kWh (-27 %).
  Fitted: tilt 23.5 deg, gain 12.1 W per W/m2 (performance ratio 0.86 at 14.1 kWp), temperature
  coefficient -0.59 %/K, south-east obstacles pass 45 % of the direct light in summer and 19 % in
  winter, the direct share is near 0 under shower symbols even with reported sunshine minutes.
- **Model B** (LightGBM on A's residual): MAE 626 W, RMSE 965 W, but the bias grows to +88 W and the
  daily error stays 4.3 kWh. The remaining error is the forecast input's own noise, not missing
  physics: not worth a second model.
- **Lead time.** Fitted on 2025 and run on the 2026 forecasts, A's MAE grows only from 647 W
  (lead 0) to 689 W (37-48 h) and stays 160-190 W better than the live model at every lead. A gain
  per lead band fitted on 2025 makes 2026 worse: no lead calibration.
- **Measured temperature** changes nothing measurable; SRF's hour-0 temperature reads about
  1.1 degC colder than the two outside sensors.
- **SRF's irradiance product shifted around 2026-01.** For hours with 6-30 sunshine minutes its
  clear-sky index rose from about 0.62 to 0.78, while the measured PV in those hours rose about
  10 %. The panels' clear-sky envelope (95th percentile of PV over clear-sky POA, per month) is flat
  from 2025 to 2026, so the system did not lose output. Hence the rolling 12-month window: it beats
  all history (2026 MAE 650 vs 660 W, bias +110 vs +172 W) and a 6-month window (666 W).
