"""Model B: LightGBM on model A's residual (measured - A), so B learns what the physics misses
(the chimney, real cloud patterns per symbol, shading details, sensor/inverter quirks).

Features: A's prediction, SRF GHI, clear-sky index, sunshine share, symbol_id (categorical),
sun elevation/azimuth at mid-hour, day-of-year (sin/cos), temperature, wind, humidity, rain
probability, rain. Forward-chaining by month like model A: for each test month, A and B are
fitted on the A.TRAIN_MONTHS months before only. Writes results/pv_fit/model_b_*.{txt,csv}.
"""

from __future__ import annotations

import lightgbm as lgb
import numpy as np
import pandas as pd

import data
import model_a as A

LGB_PARAMS = dict(objective="regression", learning_rate=0.03, num_leaves=7, min_data_in_leaf=80,
                  feature_fraction=0.8, bagging_fraction=0.8, bagging_freq=1, lambda_l2=1.0, verbose=-1)
ROUNDS = 200


def features(hours: pd.DataFrame, x: dict[str, np.ndarray], a_pred: np.ndarray) -> pd.DataFrame:
    mid = A.STEPS // 2
    doy = hours.index.day_of_year.to_numpy()
    return pd.DataFrame({
        "a_pred": a_pred,
        "ghi": x["ghi"],
        "kt": np.clip(np.divide(x["ghi"], x["ghi_cs_h"], out=np.zeros_like(x["ghi"]), where=x["ghi_cs_h"] > 5), 0, 1.5),
        "sun_frac": x["sun_frac"],
        "symbol": pd.Categorical(hours["symbol_id"].to_numpy()),
        "elev": x["el"][:, mid],
        "az": x["az"][:, mid],
        "doy_sin": np.sin(2 * np.pi * doy / 365.25),
        "doy_cos": np.cos(2 * np.pi * doy / 365.25),
        "temp": x["temp"],
        "wind": x["wind_ms"],
        "humid": hours["relhumid_Perc"].to_numpy(dtype=float),
        "rainprob": hours["rainprob_Perc"].to_numpy(dtype=float),
        "rain": hours["rain_mmh"].to_numpy(dtype=float),
    }, index=hours.index)


def main() -> None:
    hours, y = A.load_hours()
    x = A.build_inputs(hours)
    base = A.live_baseline(x, hours)
    p_all = A.fit(x, y)
    keep = ~((x["temp"] < 3) & (A.predict(p_all, x) > 1500) & (y < 0.2 * A.predict(p_all, x)))
    months = hours.index.tz_localize(None).to_period("M")
    rows = []
    for mth in sorted(set(months))[12:]:
        tr = (months < mth) & (months >= mth - A.TRAIN_MONTHS) & keep
        te = (months == mth) & keep
        if te.sum() < 50:
            continue
        pm = A.fit(A.subset(x, tr), y[tr], None)
        a_tr = A.predict(pm, A.subset(x, tr))
        a_te = A.predict(pm, A.subset(x, te))
        ftr = features(hours[tr], A.subset(x, tr), a_tr)
        fte = features(hours[te], A.subset(x, te), a_te)
        fte["symbol"] = pd.Categorical(np.asarray(fte["symbol"], dtype=int), categories=ftr["symbol"].cat.categories)
        booster = lgb.train(LGB_PARAMS, lgb.Dataset(ftr, y[tr] - a_tr), ROUNDS)
        b_te = np.clip(a_te + booster.predict(fte), 0, A.FIXED["p_max"])
        idx = hours.index[te]
        r = {"month": str(mth), "hours": int(te.sum())}
        for name, f in (("A", a_te), ("B", b_te), ("live", base[te])):
            r.update({f"{name}_{k}": v for k, v in A.metrics(y[te], f, idx).items()})
        rows.append(r)
        print(f"{mth}: live {r['live_mae_w']:.0f}  A {r['A_mae_w']:.0f}  A+B {r['B_mae_w']:.0f} W", flush=True)
    val = pd.DataFrame(rows)
    val.to_csv(data.RESULTS / "model_b_validation.csv", index=False)
    w = val["hours"] / val["hours"].sum()
    lines = ["Forward-chaining validation, hours-weighted over test months:",
             f"  {'':14s} {'live':>8s} {'A':>8s} {'A+B':>8s}"]
    for k in ("mae_w", "rmse_w", "bias_w", "daily_mae_kwh"):
        lines.append(f"  {k:14s} " + " ".join(f"{np.sum(w * val[f'{n}_{k}']):8.1f}" for n in ("live", "A", "B")))
    lines.append(f"  test months: {len(val)}, hours: {int(val['hours'].sum())}")
    imp = pd.Series(booster.feature_importance("gain"), booster.feature_name()).sort_values(ascending=False)
    lines.append("\nB feature importance (gain share, last month's model):")
    lines += [f"  {k:10s} {v / imp.sum():.3f}" for k, v in imp.items()]
    text = "\n".join(lines)
    (data.RESULTS / "model_b_fit.txt").write_text(text + "\n")
    print(text)


if __name__ == "__main__":
    main()
