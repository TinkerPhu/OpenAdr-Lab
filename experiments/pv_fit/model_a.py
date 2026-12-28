"""Model A: the constants of the running PV model pv-2026-12-27, fitted to the measured inverter output.

The model is lab-forecast's `pv_model::hour_ac_kw`, called through the binary `pv_model_eval`
(`rust_model.py`), so what is fitted is what the forecaster and the VEN run. Per SRF hour (hour-start
stamp, hour-mean values), on 12 five-minute points: the direct share of GHI from the clear-sky index
(a logistic in kt, scaled per sky condition), the terrain horizon as a 5-deg low/high band with the
near south-east obstacles passing a seasonal share, the sky diffuse factor, Faiman cell temperature and
a temperature coefficient; the hour mean of the point power. See docs/architecture/weather_forecast.md.

Fitting: scipy least_squares, soft-L1 loss, on the constants of the profile's `weather:` block.
Validation: forward-chaining by month (train on the TRAIN_MONTHS months before, predict the next): a
rolling window follows shifts of the SRF irradiance product (see README).
Each test month is also scored with the committed constants (ven-1's profile), so drift shows.
Writes results/pv_fit/model_a_{fit.txt,params.json,validation.csv} and prints ven-1's `weather:` block
and the location guard's reference values (for the host's VEN/.env only; never commit them).
"""

from __future__ import annotations

import datetime
import json
import sys

import numpy as np
import pandas as pd
import yaml
from scipy.optimize import least_squares

import data
import horizon
from rust_model import RustModel

KWP = 14.1  # the installed array
AZIMUTH = 265.73  # the roof face normal from the house geometry (house axis 175.73 + 90)
NEAR_SECTOR = (60.0, 200.0)  # azimuths where the horizon is set by obstacles < 150 m
TRAIN_MONTHS = 12
SKY = ["clear", "mostly_clear", "partly_cloudy", "overcast", "rain", "other"]

PARAMS = [  # weather-block name, start, low, high
    ("performance_ratio", 0.8, 0.4, 1.2),
    ("tilt_deg", 22.0, 10.0, 35.0),
    ("temp_coeff_pct_per_c", -0.4, -0.7, -0.1),
    ("sky_diffuse_factor", 0.9, 0.4, 1.2),
    ("kt_mid", 0.5, 0.2, 0.9),
    ("kt_width", 0.08, 0.02, 0.3),
    *[(f"direct_share.{g}", 0.8, 0.0, 1.0) for g in SKY],
    ("transmittance_summer", 0.3, 0.0, 1.0),
    ("transmittance_winter", 0.3, 0.0, 1.0),
]
NAMES = [p[0] for p in PARAMS]
LOW, HIGH = horizon.band_from_csv(data.RESULTS / "horizon_swisstopo.csv")
PROFILE = data.REPO / "VEN" / "profiles" / "ven-1.yaml"


def committed_block() -> dict:
    """The `weather:` block of ven-1's pv asset as committed: the constants the live model runs on."""
    profile = yaml.safe_load(PROFILE.read_text())
    return next(a["weather"] for a in profile["assets"] if a.get("type") == "pv" and "weather" in a)


def block(p: np.ndarray, digits: int | None = None) -> dict:
    """The profile's `weather:` block for the parameter vector `p`; rounded to `digits` only for the
    printed block (a rounded evaluation hides the small steps the fit's gradient is taken from)."""
    r = (lambda v: round(float(v), digits)) if digits is not None else float
    q = dict(zip(NAMES, p))
    return {
        "tilt_deg": r(q["tilt_deg"]), "azimuth_deg": AZIMUTH, "rated_kwp": KWP,
        "performance_ratio": r(q["performance_ratio"]),
        "temp_coeff_pct_per_c": r(q["temp_coeff_pct_per_c"]),
        "sky_diffuse_factor": r(q["sky_diffuse_factor"]), "albedo": 0.2,
        "kt_mid": r(q["kt_mid"]), "kt_width": r(q["kt_width"]),
        "direct_share": {g: r(q[f"direct_share.{g}"]) for g in SKY},
        "horizon": {"low_deg": LOW, "high_deg": HIGH, "near_obstacles": {
            "from_azimuth_deg": NEAR_SECTOR[0], "to_azimuth_deg": NEAR_SECTOR[1],
            "transmittance_summer": r(q["transmittance_summer"]),
            "transmittance_winter": r(q["transmittance_winter"])}},
    }


def predict_w(model: RustModel, p: np.ndarray) -> np.ndarray:
    return model(block(p)) * 1000.0


def fit(model: RustModel, y: np.ndarray, m: np.ndarray, p0: np.ndarray | None = None,
        max_nfev: int = 300) -> np.ndarray:
    lo = np.array([p[2] for p in PARAMS])
    hi = np.array([p[3] for p in PARAMS])
    start = np.array([p[1] for p in PARAMS]) if p0 is None else np.clip(p0, lo, hi)
    res = least_squares(lambda p: predict_w(model, p)[m] - y[m], start, bounds=(lo, hi), loss="soft_l1",
                        f_scale=500.0, x_scale="jac", diff_step=1e-3, max_nfev=max_nfev)
    return res.x


def load_hours(age: int = 0, measured_temperature: bool = True) -> tuple[pd.DataFrame, np.ndarray]:
    """SRF hours at lead `age` with the measured PV (W). Days without PV data are outages; a bright hour
    without a reading is an outage too (the inverter reports whenever it produces)."""
    wx = data.weather().xs(age, level="age_h").rename(columns={"temperature_C": "temperature_c"})
    meas = data.measured_temperature_c() if measured_temperature else pd.DataFrame()
    if not meas.empty:
        m = meas["t_out_b"].combine_first(meas["t_out_a"]).reindex(wx.index)
        wx["temp_source"] = np.where(m.notna(), "measured", "srf")
        wx["temperature_c"] = m.combine_first(wx["temperature_c"])
    else:
        wx["temp_source"] = "srf"
    pv = data.pv_w()
    wx = wx[wx.index.normalize().isin(list(data.pv_days()))]
    wx = wx[wx["irradiance_Wm2"] > 0].dropna(subset=["irradiance_Wm2", "temperature_c"])
    missing = ~wx.index.isin(pv.index)
    wx = wx[~(missing & (wx["irradiance_Wm2"] > 50))]
    return wx, pv.reindex(wx.index).fillna(0.0).to_numpy()


def metrics(y: np.ndarray, f: np.ndarray, idx: pd.DatetimeIndex) -> dict[str, float]:
    e = f - y
    daily = pd.Series(e, idx).groupby(idx.normalize()).sum() / 1000
    return {"mae_w": float(np.mean(np.abs(e))), "rmse_w": float(np.sqrt(np.mean(e**2))),
            "bias_w": float(np.mean(e)), "daily_mae_kwh": float(np.mean(np.abs(daily)))}


def yaml_block(b: dict) -> str:
    """ven-1's `weather:` block as profile YAML (indented for the asset)."""
    flat = lambda xs: "[" + ", ".join(f"{x:g}" for x in xs) + "]"
    h, n = b["horizon"], b["horizon"]["near_obstacles"]
    lines = ["    weather:", f"      fit: pv-{datetime.date.today().isoformat()}"]
    for k in ("tilt_deg", "azimuth_deg", "rated_kwp", "performance_ratio", "temp_coeff_pct_per_c",
              "sky_diffuse_factor", "albedo", "kt_mid", "kt_width"):
        lines.append(f"      {k}: {b[k]:g}")
    lines.append("      direct_share: {" + ", ".join(f"{g}: {v:g}" for g, v in b["direct_share"].items()) + "}")
    lines += ["      horizon:", f"        low_deg: {flat(h['low_deg'])}", f"        high_deg: {flat(h['high_deg'])}",
              "        near_obstacles: {" + ", ".join(f"{k}: {v:g}" for k, v in n.items()) + "}"]
    return "\n".join(lines)


def main() -> None:
    hours, y = load_hours()
    counts = hours["symbol_id"].abs().value_counts(dropna=False)
    print(f"daylight hours: {len(hours)}, measured temp share: {(hours.temp_source == 'measured').mean():.2f}",
          flush=True)
    print("symbols:", dict(counts), flush=True)
    model = RustModel(data.site(), hours)
    try:
        # full fit, then drop likely snow-covered / outage hours (far below the model in the cold) and refit
        everything = np.ones(len(y), dtype=bool)
        p = fit(model, y, everything)
        f = predict_w(model, p)
        temp = hours["temperature_c"].to_numpy(dtype=float)
        keep = ~((temp < 3) & (f > 1500) & (y < 0.2 * f))
        print(f"dropped as snow/outage: {int((~keep).sum())} hours", flush=True)
        p = fit(model, y, keep, p)
        lines = ["Model A (pv-2026-12-27 through pv_model_eval), full fit (all months):"]
        lines += [f"  {n:22s} {v:10.4f}" for n, v in zip(NAMES, p)]

        committed = model(committed_block()) * 1000.0
        months = hours.index.tz_localize(None).to_period("M")
        rows = []
        for mth in sorted(set(months))[TRAIN_MONTHS:]:
            tr = (months < mth) & (months >= mth - TRAIN_MONTHS) & keep
            te = (months == mth) & keep
            if te.sum() < 50:
                continue
            pm = fit(model, y, tr, p, max_nfev=60)
            ma = metrics(y[te], predict_w(model, pm)[te], hours.index[te])
            mc = metrics(y[te], committed[te], hours.index[te])
            rows.append({"month": str(mth), "hours": int(te.sum()), **ma,
                         **{f"committed_{k}": v for k, v in mc.items()}})
            print(f"{mth}: refit mae {ma['mae_w']:.0f} W bias {ma['bias_w']:.0f} W | committed mae "
                  f"{mc['mae_w']:.0f} W bias {mc['bias_w']:.0f} W", flush=True)
        val = pd.DataFrame(rows)
        val.to_csv(data.RESULTS / "model_a_validation.csv", index=False)
        w = val["hours"] / val["hours"].sum()
        lines.append("\nForward-chaining validation (hours-weighted over test months):")
        lines.append(f"  {'':14s} {'refit':>8s} {'committed':>10s}")
        lines += [f"  {k:14s} {np.sum(w * val[k]):8.1f} {np.sum(w * val['committed_' + k]):10.1f}"
                  for k in ("mae_w", "rmse_w", "bias_w", "daily_mae_kwh")]
        lines.append(f"  test months: {len(val)}, hours: {int(val['hours'].sum())}")

        # ven-1's block: the constants of the latest training window, as the live model would be refitted
        last = max(set(months))
        window = (months > last - TRAIN_MONTHS) & keep
        p_live = fit(model, y, window, p)
        live = block(p_live, digits=4)
    finally:
        model.close()
    text = "\n".join(lines)
    (data.RESULTS / "model_a_fit.txt").write_text(text + "\n")
    (data.RESULTS / "model_a_params.json").write_text(json.dumps(live, indent=1) + "\n")
    print(text)
    print(f"\nven-1 weather block (last {TRAIN_MONTHS} months), for VEN/profiles/ven-1.yaml:")
    print(yaml_block(live))
    lat, lon = data.site()
    print("\nLocation guard reference, for the host's VEN/.env only (never a file in the repo):")
    print(f"PV_FIT_REFERENCE_LAT_DEG={lat}\nPV_FIT_REFERENCE_LON_DEG={lon}")


if __name__ == "__main__":
    sys.exit(main())
