"""Load the extracted PV-fit data (experiments/results/pv_fit/raw) into pandas frames.

Inputs, one file per UTC day, written by extract.sh (InfluxDB annotated CSV):
  pv_<day>.csv     hourly mean inverter AC power in W, stamped at the hour START (timeSrc "_start")
  wx_<day>.csv     SRF WeatherForecast, every lead age_h 0..48, `_time` = START of the forecast hour
  t_out_a_<day>.csv, t_out_b_<day>.csv   hourly mean measured outside temperature (C), hour start

The site position is private: it is read from results/pv_fit/site.json (gitignored), never written
into this repo. Everything is UTC. A missing PV hour at night means 0 W; a missing PV day is an outage.
"""

from __future__ import annotations

import io
import json
from pathlib import Path

import pandas as pd

REPO = Path(__file__).resolve().parents[2]
RESULTS = Path(__file__).resolve().parents[1] / "results" / "pv_fit"
RAW = RESULTS / "raw"
CACHE = RESULTS / "cache"


def site() -> tuple[float, float]:
    loc = json.loads((RESULTS / "site.json").read_text())
    return float(loc["latitude_deg"]), float(loc["longitude_deg"])


def _read_influx_csv(path: Path) -> pd.DataFrame:
    # InfluxDB annotated CSV: one block per table, blocks separated by a blank line, each with
    # its own header (the column set may differ between blocks).
    blocks = [b for b in path.read_text().replace("\r\n", "\n").split("\n\n") if b.strip()]
    if not blocks:
        return pd.DataFrame()
    df = pd.concat([pd.read_csv(io.StringIO(b)) for b in blocks], ignore_index=True)
    df = df.drop(columns=[c for c in ("Unnamed: 0", "result", "table") if c in df.columns])
    if "_time" not in df.columns:
        return pd.DataFrame()
    df["_time"] = pd.to_datetime(df["_time"], utc=True)
    return df


def _series(pattern: str) -> pd.Series:
    frames = [_read_influx_csv(p) for p in sorted(RAW.glob(pattern))]
    frames = [f for f in frames if not f.empty]
    if not frames:
        return pd.Series(dtype=float)
    df = pd.concat(frames).drop_duplicates("_time").set_index("_time").sort_index()
    return df["_value"].astype(float)


def pv_w() -> pd.Series:
    """Hourly mean AC power (W) at hour start; only hours the inverter reported."""
    return _series("pv_*.csv")


def pv_days() -> set[pd.Timestamp]:
    """UTC days with any PV data (a day without it is an outage, not a dark day)."""
    s = pv_w()
    return set(s.index.normalize().unique())


def weather() -> pd.DataFrame:
    """All SRF leads: index (_time, age_h); columns as InfluxDB fields. Cached as a pickle."""
    CACHE.mkdir(exist_ok=True)
    cache = CACHE / "weather.pkl"
    files = sorted(RAW.glob("wx_*.csv"))
    if cache.exists() and cache.stat().st_mtime > max(f.stat().st_mtime for f in files):
        return pd.read_pickle(cache)
    frames = [_read_influx_csv(p) for p in files]
    df = pd.concat([f for f in frames if not f.empty])
    df["age_h"] = df["age_h"].astype(int)
    df = df.drop_duplicates(["_time", "age_h"]).set_index(["_time", "age_h"]).sort_index()
    df.to_pickle(cache)
    return df


def measured_temperature_c() -> pd.DataFrame:
    """Hourly outside temperature: columns t_out_a, t_out_b (NaN where absent)."""
    out = {}
    for name in ("t_out_a", "t_out_b"):
        out[name] = _series(f"{name}_*.csv")
    return pd.DataFrame(out)
