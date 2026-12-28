"""Forecast skill by lead time. Model A (pv-2026-12-27 through `pv_model_eval`) is fitted on the age-0
hours of the TRAIN_MONTHS before 2026 and applied to the SRF forecasts of 2026 at every lead
(age_h 0..48), with the forecast's own temperature (the measured one is not known ahead). A per-lead-band
gain is fitted on the pre-2026 forecasts (the calibration candidate) and tested on 2026.
Writes results/pv_fit/lead_check.txt.
"""

from __future__ import annotations

import numpy as np
import pandas as pd

import data
import model_a as A
from rust_model import RustModel

BANDS = [(0, 0), (1, 6), (7, 12), (13, 24), (25, 36), (37, 48)]
SPLIT = pd.Timestamp("2026-01-01", tz="UTC")


def main() -> None:
    hours0, y0 = A.load_hours()
    tr = (hours0.index < SPLIT) & (hours0.index >= SPLIT - pd.DateOffset(months=A.TRAIN_MONTHS))
    model0 = RustModel(data.site(), hours0)
    try:
        p = A.fit(model0, y0, tr)
    finally:
        model0.close()
    lines = [f"Model A fitted on the age-0 hours of the {A.TRAIN_MONTHS} months before 2026; tested on 2026 "
             "forecasts (SRF temperature).",
             f"{'lead band':>10s} {'hours':>6s} {'A MAE':>7s} {'A bias':>7s} {'A+gain MAE':>10s} {'gain':>6s}"]
    for lo, hi in BANDS:
        ys, fs, ts = [], [], []
        for age in range(lo, hi + 1):
            h, y = A.load_hours(age, measured_temperature=False)
            model = RustModel(data.site(), h)
            try:
                fs.append(A.predict_w(model, p))
            finally:
                model.close()
            ys.append(y), ts.append(h.index)
        y, f, t = np.concatenate(ys), np.concatenate(fs), pd.DatetimeIndex(np.concatenate(ts))
        cal = t < SPLIT
        gain = float(np.sum(y[cal] * f[cal]) / np.sum(f[cal] ** 2))
        te = ~cal
        lines.append(f"{lo:>4d}-{hi:<5d} {te.sum():6d} {np.mean(np.abs(f[te] - y[te])):7.0f} "
                     f"{np.mean(f[te] - y[te]):7.0f} {np.mean(np.abs(gain * f[te] - y[te])):10.0f} {gain:6.3f}")
        print(lines[-1], flush=True)
    (data.RESULTS / "lead_check.txt").write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
