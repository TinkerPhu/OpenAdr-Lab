"""Step 1: which instant does an hourly SRF value and an hourly PV mean belong to?

Hypothesis: SRF `_time` is the hour START and its irradiance is the hour MEAN, so the
live model (sun evaluated at valid_at) computes the sun ~30 min early.

Tests, on fully sunny age-0 hours (sunshine_minh == 60):
  A. SRF time base: SRF GHI vs the clear-sky GHI averaged over [t+s, t+s+1h) for shifts s.
     The best s says where SRF's hour really lies (0 = hour start as claimed).
  B. PV time base: measured PV vs the clear-sky plane-of-array irradiance (horizon-masked)
     averaged over [t+s, t+s+1h). The best s should be 0 (we stamp PV at the window start).
  C. Live-model variants on all daylight age-0 hours: kt = GHI_srf / GHI_clear, times POA_clear,
     with the sun at the hour start (live today), at mid-hour, and as the hour average.

Writes results/pv_fit/timing_check.txt.
"""

from __future__ import annotations

import numpy as np
import pandas as pd
import pvlib

import data

TILT, AZ = 22.0, 267.0
STEP = "5min"


def clear_sky_grid(index: pd.DatetimeIndex, horizon: pd.Series) -> pd.DataFrame:
    lat, lon = data.site()
    alt = float(pvlib.location.lookup_altitude(lat, lon))
    loc = pvlib.location.Location(lat, lon, altitude=alt)
    t = pd.date_range(index.min() - pd.Timedelta("3h"), index.max() + pd.Timedelta("4h"), freq=STEP, tz="UTC")
    sp = loc.get_solarposition(t)
    cs = loc.get_clearsky(t, model="ineichen", solar_position=sp)
    hz = np.interp(sp["azimuth"].to_numpy() % 360, horizon.index.to_numpy(), horizon.to_numpy(), period=360)
    sunlit = (sp["apparent_elevation"].to_numpy() > hz).astype(float)
    poa = pvlib.irradiance.get_total_irradiance(
        TILT, AZ, sp["apparent_zenith"], sp["azimuth"], cs["dni"] * sunlit, cs["ghi"], cs["dhi"],
        dni_extra=pvlib.irradiance.get_extra_radiation(t), model="haydavies",
    )["poa_global"].fillna(0.0)
    return pd.DataFrame({"ghi": cs["ghi"], "poa": poa, "elev": sp["apparent_elevation"]}, index=t)


def hour_mean(grid: pd.Series, hours: pd.DatetimeIndex, shift_min: int) -> np.ndarray:
    """Mean of `grid` over [h+s, h+s+60min) for each hour start h."""
    steps = int(pd.Timedelta("1h") / pd.Timedelta(STEP))
    out = np.zeros(len(hours))
    for k in range(steps):
        out += grid.reindex(hours + pd.Timedelta(minutes=shift_min) + k * pd.Timedelta(STEP)).to_numpy()
    return out / steps


def best_scale_rmse(y: np.ndarray, x: np.ndarray) -> tuple[float, float]:
    k = float(np.dot(x, y) / np.dot(x, x))
    return k, float(np.sqrt(np.mean((y - k * x) ** 2)))


def main() -> None:
    wx = data.weather().xs(0, level="age_h")
    pv = data.pv_w()
    horizon = pd.read_csv(data.RESULTS / "horizon_swisstopo.csv", index_col="azimuth_deg")["mean"]
    grid = clear_sky_grid(wx.index, horizon)
    lines: list[str] = []

    sunny = wx[(wx["sunshine_minh"] >= 60) & (wx["irradiance_Wm2"] > 0)]
    lines.append(f"age-0 hours: {len(wx)}, fully sunny with irradiance: {len(sunny)}")

    lines.append("\nA. SRF GHI vs clear-sky GHI hour-mean over [t+s, t+s+1h)  (s in minutes)")
    shifts = range(-90, 91, 10)
    for s in shifts:
        x = hour_mean(grid["ghi"], sunny.index, s)
        ok = x > 20
        k, r = best_scale_rmse(sunny["irradiance_Wm2"].to_numpy()[ok], x[ok])
        am = sunny.index[ok].hour < 11
        ratio = sunny["irradiance_Wm2"].to_numpy()[ok] / x[ok]
        lines.append(f"  s={s:+4d}  k={k:.3f}  rmse={r:6.1f} W/m2  ratio am={np.median(ratio[am]):.3f} pm={np.median(ratio[~am]):.3f}")

    pv_hours = sunny.index.intersection(pv.index)
    lines.append(f"\nB. measured PV vs clear-sky POA hour-mean (horizon-masked), {len(pv_hours)} sunny hours with PV")
    for s in shifts:
        x = hour_mean(grid["poa"], pv_hours, s)
        ok = x > 20
        k, r = best_scale_rmse(pv.reindex(pv_hours).to_numpy()[ok], x[ok])
        lines.append(f"  s={s:+4d}  W per W/m2={k:6.2f}  rmse={r:6.0f} W")

    lines.append("\nC. live-model variants, all daylight age-0 hours with PV: kt x POA_clear")
    day = wx[wx["irradiance_Wm2"] > 0].index.intersection(pv.index)
    ghi = wx.loc[day, "irradiance_Wm2"].to_numpy(dtype=float)
    y = pv.reindex(day).to_numpy()
    variants = {
        "sun at hour start (live)": (grid["ghi"].reindex(day).to_numpy(), grid["poa"].reindex(day).to_numpy()),
        "sun at mid-hour": (
            grid["ghi"].reindex(day + pd.Timedelta("30min")).to_numpy(),
            grid["poa"].reindex(day + pd.Timedelta("30min")).to_numpy(),
        ),
        "hour average": (hour_mean(grid["ghi"], day, 0), hour_mean(grid["poa"], day, 0)),
    }
    for name, (gc, pc) in variants.items():
        kt = np.clip(np.divide(ghi, gc, out=np.zeros_like(ghi), where=gc > 5), 0, 1.5)
        x = kt * pc
        k, r = best_scale_rmse(y, x)
        lines.append(f"  {name:26s} W per W/m2={k:6.2f}  rmse={r:6.0f} W  mean|err|={np.mean(np.abs(y - k * x)):5.0f} W")

    text = "\n".join(lines)
    (data.RESULTS / "timing_check.txt").write_text(text + "\n")
    print(text)


if __name__ == "__main__":
    main()
