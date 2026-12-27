"""Step D: forecast skill by lead time. Model A is fitted on the age-0 hours of 2025 and applied to
the SRF forecasts of 2026 at every lead (age_h 0..48), next to the live pv-weather-1 shape.
A per-lead-band gain is fitted on the 2025 forecasts (the calibration candidate) and tested on 2026.
Writes results/pv_fit/lead_check.txt.
"""

from __future__ import annotations

import numpy as np
import pandas as pd

import data
import model_a as A

BANDS = [(0, 0), (1, 6), (7, 12), (13, 24), (25, 36), (37, 48)]
SPLIT = pd.Timestamp("2026-01-01", tz="UTC")


def lead_hours(age: int, wx_all: pd.DataFrame, pv: pd.Series) -> tuple[pd.DataFrame, np.ndarray]:
    # a forecast only has the forecast temperature; the measured value is not known ahead
    wx = wx_all.xs(age, level="age_h").rename(columns={"temperature_C": "temperature_c"})
    wx = wx[wx.index.normalize().isin(list(set(pv.index.normalize())))]
    wx = wx[wx["irradiance_Wm2"] > 0].dropna(subset=["irradiance_Wm2", "sunshine_minh", "temperature_c"])
    missing = ~wx.index.isin(pv.index)
    wx = wx[~(missing & (wx["irradiance_Wm2"] > 50))]
    return wx, pv.reindex(wx.index).fillna(0.0).to_numpy()


def main() -> None:
    hours0, y0 = A.load_hours()
    x0 = A.build_inputs(hours0)
    tr = (hours0.index < SPLIT) & (hours0.index >= SPLIT - pd.DateOffset(months=A.TRAIN_MONTHS))
    p = A.fit(A.subset(x0, tr), y0[tr])
    wx_all, pv = data.weather(), data.pv_w()
    lines = ["Model A fitted on the age-0 hours of 2025; tested on 2026 forecasts (SRF temperature).",
             f"{'lead band':>10s} {'hours':>6s} {'live MAE':>9s} {'A MAE':>7s} {'A bias':>7s} {'A+gain MAE':>10s} {'gain':>6s}"]
    for lo, hi in BANDS:
        ys, fs, bs, ts = [], [], [], []
        for age in range(lo, hi + 1):
            h, y = lead_hours(age, wx_all, pv)
            x = A.build_inputs(h)
            ys.append(y); fs.append(A.predict(p, x)); bs.append(A.live_baseline(x, h)); ts.append(h.index)
        y, f, b, t = np.concatenate(ys), np.concatenate(fs), np.concatenate(bs), np.concatenate(ts)
        t = pd.DatetimeIndex(t)
        cal = t < SPLIT
        gain = float(np.sum(y[cal] * f[cal]) / np.sum(f[cal] ** 2))
        te = ~cal
        lines.append(f"{lo:>4d}-{hi:<5d} {te.sum():6d} {np.mean(np.abs(b[te] - y[te])):9.0f} {np.mean(np.abs(f[te] - y[te])):7.0f} "
                     f"{np.mean(f[te] - y[te]):7.0f} {np.mean(np.abs(gain * f[te] - y[te])):10.0f} {gain:6.3f}")
        print(lines[-1], flush=True)
    (data.RESULTS / "lead_check.txt").write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
