"""Model A: a physical PV chain with fitted constants, evaluated on a 5-minute sub-grid per hour.

Per SRF hour (hour-start stamp, hour-mean values):
  1. clear-sky sun (Ineichen) on 12 sub-steps; the hour's direct horizontal share is
     B = min(GHI, a[symbol group] * sunshine_minh/60 * clear-sky direct horizontal), D = GHI - B;
     the direct part is spread over the sub-steps like the clear-sky DNI.
  2. plane of array: direct * cos(AOI) * IAM * shade + D * k_sky * (1+cos tilt)/2 + albedo part.
     shade = share of field points above the terrain horizon (swisstopo mesh, 9 points); the
     near south-east obstacles let tau(season) through; a chimney term removes c_ch of the
     direct light around (az_c, elevation > e_c).
  3. cell temperature (Faiman, fixed u0/u1) and a fitted temperature coefficient; AC clip.
  4. hour mean of the sub-step power vs the measured hourly mean (W).

Fitting: scipy least_squares, soft-L1 loss. Validation: forward-chaining by month (train on the
TRAIN_MONTHS months before, predict the next). A rolling window beats all history: SRF's
irradiance product shifted around 2026-01 (see README), and a window follows such shifts. Baseline: the live pv-weather-1 shape (clear-sky index
times clear-sky POA with the sun at the hour start, 14.4 kWp x 0.84, NOCT temperature).
Writes results/pv_fit/model_a_*.{txt,csv}.
"""

from __future__ import annotations

import sys

import numpy as np
import pandas as pd
import pvlib
from scipy.optimize import least_squares

import data

STEPS = 12
SYMBOL_GROUPS = {
    "sunny": [1],
    "mostly_sunny": [10, 11],
    "partly": [3],
    "showers": [4, 5, 23, 25, 26],
    "overcast": [6, 19, 20, 21, 22, 27],
}
NEAR_SECTOR = (60.0, 200.0)  # azimuths where the horizon is set by obstacles < 150 m
KWP = 14.1
TRAIN_MONTHS = 12
ALBEDO = 0.2
U0, U1 = 25.0, 6.84

PARAMS = [  # name, start, low, high
    ("gain", 10.0, 5.0, 16.0),
    ("tilt", 22.0, 10.0, 35.0),
    ("azimuth", 267.0, 240.0, 295.0),
    ("k_sky", 0.9, 0.4, 1.2),
    *[(f"a_{g}", 0.8, 0.0, 1.6) for g in SYMBOL_GROUPS],
    ("a_other", 0.5, 0.0, 1.6),
    ("tau_summer", 0.2, 0.0, 1.0),
    ("tau_winter", 0.5, 0.0, 1.0),
    ("c_chimney", 0.05, 0.0, 0.5),
    ("az_chimney", 190.0, 140.0, 240.0),
    ("el_chimney", 50.0, 25.0, 68.0),
    ("gamma", -0.0037, -0.007, -0.001),
    ("p_max", 11000.0, 6000.0, 15000.0),
]
# Held fixed (not fitted). p_max: the best hourly mean ever seen is 10.3 kW, so the clip never binds
# and cannot be estimated. azimuth: the roof face normal from the house geometry (house axis 175.73
# + 90), unless --free-azimuth.
# c_chimney: hourly data cannot resolve the ~4 % chimney shadow (two fits put it at 0 and at an
# unrelated azimuth); it is left to the residual model B.
FIXED: dict[str, float] = {"p_max": 11000.0, "azimuth": 265.73, "c_chimney": 0.0, "az_chimney": 190.0, "el_chimney": 50.0}
if "--free-azimuth" in sys.argv:
    FIXED.pop("azimuth")
TAG = "_free_az" if "--free-azimuth" in sys.argv else ""
NAMES = [p[0] for p in PARAMS]
FREE = [p for p in PARAMS if p[0] not in FIXED]


def symbol_group_index(symbol: np.ndarray) -> np.ndarray:
    idx = np.full(len(symbol), len(SYMBOL_GROUPS), dtype=int)
    for i, codes in enumerate(SYMBOL_GROUPS.values()):
        idx[np.isin(symbol, codes)] = i
    return idx


def build_inputs(hours: pd.DataFrame) -> dict[str, np.ndarray]:
    """Sub-step geometry and per-hour weather for SRF hours (index: hour start, UTC)."""
    lat, lon = data.site()
    loc = pvlib.location.Location(lat, lon, altitude=float(pvlib.location.lookup_altitude(lat, lon)))
    h = hours.index
    t = (h.values[:, None] + (np.arange(STEPS) * 5 + 2.5)[None, :] * np.timedelta64(60, "s")).ravel()
    t = pd.DatetimeIndex(t, tz="UTC")
    sp = loc.get_solarposition(t)
    cs = loc.get_clearsky(t, model="ineichen", solar_position=sp)
    horizon = pd.read_csv(data.RESULTS / "horizon_swisstopo.csv", index_col="azimuth_deg")
    az = sp["azimuth"].to_numpy() % 360
    el = sp["apparent_elevation"].to_numpy()
    pts = [c for c in horizon.columns if c.startswith("p")]
    sunlit = np.mean(
        [el > np.interp(az, horizon.index.to_numpy(), horizon[c].to_numpy(), period=360) for c in pts], axis=0
    )
    near = (az >= NEAR_SECTOR[0]) & (az <= NEAR_SECTOR[1])
    shape = (len(h), STEPS)
    zen = sp["apparent_zenith"].to_numpy()
    dni_cs = cs["dni"].to_numpy()
    bh_cs = dni_cs * np.clip(np.cos(np.radians(zen)), 0, None)
    doy = h.day_of_year.to_numpy()
    temp = hours["temperature_c"].to_numpy(dtype=float)
    return {
        "zen": zen.reshape(shape), "az": az.reshape(shape), "el": el.reshape(shape),
        "dni_cs": dni_cs.reshape(shape), "bh_cs_h": bh_cs.reshape(shape).mean(axis=1),
        "ghi_cs_h": cs["ghi"].to_numpy().reshape(shape).mean(axis=1),
        "sunlit": sunlit.reshape(shape), "near": near.reshape(shape),
        "ghi": hours["irradiance_Wm2"].to_numpy(dtype=float),
        "sun_frac": hours["sunshine_minh"].to_numpy(dtype=float) / 60.0,
        "group": symbol_group_index(hours["symbol_id"].to_numpy()),
        "temp": temp, "wind_ms": hours["windspeed_kmh"].to_numpy(dtype=float) / 3.6,
        # leaf season: 1 in mid-July, 0 in mid-January
        "leaf": 0.5 - 0.5 * np.cos(2 * np.pi * (doy - 15) / 365.25),
    }


def full_params(p_free: np.ndarray) -> dict[str, float]:
    return {**dict(zip([f[0] for f in FREE], p_free)), **FIXED}


def predict(p: np.ndarray, x: dict[str, np.ndarray]) -> np.ndarray:
    q = full_params(p)
    a = np.array([q[f"a_{g}"] for g in SYMBOL_GROUPS] + [q["a_other"]])[x["group"]]
    bh = np.minimum(x["ghi"], a * x["sun_frac"] * x["bh_cs_h"])
    dh = x["ghi"] - bh
    scale = np.divide(bh, x["bh_cs_h"], out=np.zeros_like(bh), where=x["bh_cs_h"] > 1)
    dni = scale[:, None] * x["dni_cs"]
    tilt, azi = np.radians(q["tilt"]), np.radians(q["azimuth"])
    zr, ar = np.radians(x["zen"]), np.radians(x["az"])
    cos_aoi = np.cos(zr) * np.cos(tilt) + np.sin(zr) * np.sin(tilt) * np.cos(ar - azi)
    cos_aoi = np.clip(cos_aoi, 0, None)
    iam = np.clip(1 - 0.05 * (1 / np.maximum(cos_aoi, 0.05) - 1), 0, 1)
    tau = q["tau_winter"] + (q["tau_summer"] - q["tau_winter"]) * x["leaf"]
    shade = x["sunlit"] + (1 - x["sunlit"]) * x["near"] * tau[:, None]
    chim = np.exp(-(((x["az"] - q["az_chimney"]) / 15.0) ** 2)) / (1 + np.exp(-(x["el"] - q["el_chimney"]) / 3.0))
    shade = shade * (1 - q["c_chimney"] * chim)
    poa = (
        dni * cos_aoi * iam * shade
        + (dh * q["k_sky"] * (1 + np.cos(tilt)) / 2)[:, None]
        + (x["ghi"] * ALBEDO * (1 - np.cos(tilt)) / 2)[:, None]
    )
    poa = np.where(x["el"] > 0, poa, 0.0)
    t_cell = x["temp"][:, None] + poa / (U0 + U1 * x["wind_ms"][:, None])
    p_dc = q["gain"] * poa * (1 + q["gamma"] * (t_cell - 25))
    return np.clip(p_dc, 0, q["p_max"]).mean(axis=1)


def live_baseline(x: dict[str, np.ndarray], hours: pd.DataFrame) -> np.ndarray:
    """pv-weather-1 shape: kt x clear-sky POA, sun at the hour start, 14.4 kWp x 0.84, NOCT 45."""
    lat, lon = data.site()
    loc = pvlib.location.Location(lat, lon, altitude=float(pvlib.location.lookup_altitude(lat, lon)))
    sp = loc.get_solarposition(hours.index)
    cs = loc.get_clearsky(hours.index, model="ineichen", solar_position=sp)
    poa_cs = pvlib.irradiance.get_total_irradiance(
        22, 267, sp["apparent_zenith"], sp["azimuth"], cs["dni"], cs["ghi"], cs["dhi"]
    )["poa_global"].fillna(0).to_numpy()
    ghi_cs = cs["ghi"].to_numpy()
    kt = np.clip(np.divide(x["ghi"], ghi_cs, out=np.zeros_like(x["ghi"]), where=ghi_cs > 1), 0, 1.5)
    poa = kt * poa_cs
    t_cell = x["temp"] + (45 - 20) / 800 * poa
    return np.clip(14.4 * 0.84 * poa * (1 - 0.004 * (t_cell - 25)), 0, None)


def subset(x: dict[str, np.ndarray], m: np.ndarray) -> dict[str, np.ndarray]:
    return {k: v[m] for k, v in x.items()}


def fit(x: dict[str, np.ndarray], y: np.ndarray, p0: np.ndarray | None = None) -> np.ndarray:
    lo = np.array([p[2] for p in FREE])
    hi = np.array([p[3] for p in FREE])
    start = np.array([p[1] for p in FREE]) if p0 is None else p0
    res = least_squares(lambda p: predict(p, x) - y, start, bounds=(lo, hi), loss="soft_l1", f_scale=500.0,
                        x_scale="jac", max_nfev=400)
    return res.x


def load_hours() -> tuple[pd.DataFrame, np.ndarray]:
    wx = data.weather().xs(0, level="age_h").rename(columns={"temperature_C": "temperature_c"})
    meas = data.measured_temperature_c()
    if not meas.empty:
        m = meas["t_out_b"].combine_first(meas["t_out_a"]).reindex(wx.index)
        wx["temp_source"] = np.where(m.notna(), "measured", "srf")
        wx["temperature_c"] = m.combine_first(wx["temperature_c"])
    else:
        wx["temp_source"] = "srf"
    pv = data.pv_w()
    days = data.pv_days()
    wx = wx[wx.index.normalize().isin(list(days))]  # drop outage days
    wx = wx[wx["irradiance_Wm2"] > 0].dropna(subset=["irradiance_Wm2", "sunshine_minh", "temperature_c"])
    # The inverter reports whenever it produces: a bright hour with no point at all is an outage
    # (it stopped mid-day), a dim one produced ~0.
    missing = ~wx.index.isin(pv.index)
    wx = wx[~(missing & (wx["irradiance_Wm2"] > 50))]
    y = pv.reindex(wx.index).fillna(0.0).to_numpy()
    return wx, y


def metrics(y: np.ndarray, f: np.ndarray, idx: pd.DatetimeIndex) -> dict[str, float]:
    e = f - y
    daily = pd.Series(e, idx).groupby(idx.normalize()).sum() / 1000
    return {"mae_w": float(np.mean(np.abs(e))), "rmse_w": float(np.sqrt(np.mean(e**2))),
            "bias_w": float(np.mean(e)), "daily_mae_kwh": float(np.mean(np.abs(daily)))}


def main() -> None:
    hours, y = load_hours()
    x = build_inputs(hours)
    print(f"daylight hours: {len(hours)}, measured temp share: {(hours.temp_source == 'measured').mean():.2f}", flush=True)
    base = live_baseline(x, hours)

    # full fit, then drop likely snow-covered / outage hours (far below the model in the cold) and refit
    p = fit(x, y)
    f = predict(p, x)
    snow = (x["temp"] < 3) & (f > 1500) & (y < 0.2 * f)
    keep = ~snow
    p = fit(subset(x, keep), y[keep], p)
    print(f"dropped as snow/outage: {int(snow.sum())} hours", flush=True)

    lines = ["Model A, full fit (all months):"]
    q = full_params(p)
    lines += [f"  {n:14s} {q[n]:10.4f}{'  (fixed)' if n in FIXED else ''}" for n in NAMES]
    lines.append(f"  implied PR at STC: {q['gain'] / KWP:.3f} (gain / {KWP} kWp)")

    # forward-chaining validation by month
    months = hours.index.tz_localize(None).to_period("M")
    rows = []
    month_list = sorted(set(months))
    for mth in month_list[12:]:
        tr = (months < mth) & (months >= mth - TRAIN_MONTHS) & keep
        te = (months == mth) & keep
        if te.sum() < 50:
            continue
        pm = fit(subset(x, tr), y[tr], p)
        fa = predict(pm, subset(x, te))
        ma = metrics(y[te], fa, hours.index[te])
        mb = metrics(y[te], base[te], hours.index[te])
        rows.append({"month": str(mth), "hours": int(te.sum()),
                     **{f"A_{k}": v for k, v in ma.items()}, **{f"live_{k}": v for k, v in mb.items()}})
        print(f"{mth}: A mae {ma['mae_w']:.0f} W, live mae {mb['mae_w']:.0f} W", flush=True)
    val = pd.DataFrame(rows)
    val.to_csv(data.RESULTS / f"model_a_validation{TAG}.csv", index=False)
    tot = val[["hours"]].sum()
    w = val["hours"] / tot["hours"]
    lines.append("\nForward-chaining validation (hours-weighted over test months):")
    for k in ("mae_w", "rmse_w", "bias_w", "daily_mae_kwh"):
        lines.append(f"  {k:14s} model A {np.sum(w * val['A_' + k]):8.1f}   live {np.sum(w * val['live_' + k]):8.1f}")
    lines.append(f"  test months: {len(val)}, hours: {int(tot['hours'])}")
    text = "\n".join(lines)
    (data.RESULTS / f"model_a_fit{TAG}.txt").write_text(text + "\n")
    pd.Series(q).to_csv(data.RESULTS / f"model_a_params{TAG}.csv", header=["value"])
    print(text)


if __name__ == "__main__":
    sys.exit(main())
