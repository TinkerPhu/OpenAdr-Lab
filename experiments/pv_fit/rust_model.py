"""The running PV model, pv-weather-2, called from Python: the fit evaluates exactly what the forecaster
and the VEN run (lab-forecast `pv_model::hour_ac_kw`, through the binary `pv_model_eval`).

Build the binary once:

    cargo build --release --manifest-path lab-forecast/Cargo.toml --bin pv_model_eval

`PV_MODEL_EVAL` overrides the command that starts it, e.g. on Windows without a C++ linker, with the
binary built in WSL: `PV_MODEL_EVAL="wsl /mnt/c/<repo>/lab-forecast/target/release/pv_model_eval"`.
The protocol is in `lab-forecast/src/pv_model_eval.rs`.
"""

from __future__ import annotations

import json
import math
import os
import shlex
import subprocess
from pathlib import Path

import numpy as np
import pandas as pd

REPO = Path(__file__).resolve().parents[2]
BIN = REPO / "lab-forecast" / "target" / "release" / ("pv_model_eval.exe" if os.name == "nt" else "pv_model_eval")

# The weather publisher's SRF symbol -> sky_condition table (sign dropped), so the fit sees what the
# forecaster receives. A code outside it goes out as "unknown", as the publisher sends it.
SRF_SKY_CONDITION = {1: "clear", 10: "mostly_clear", 3: "partly_cloudy", 19: "overcast", 20: "rain", 4: "rain",
                     25: "rain", 5: "thunderstorm", 21: "snow", 6: "snow", 22: "sleet", 8: "sleet", 2: "fog",
                     17: "fog"}


def sky_condition(symbol_id: float) -> str | None:
    if symbol_id is None or (isinstance(symbol_id, float) and math.isnan(symbol_id)):
        return None
    return SRF_SKY_CONDITION.get(abs(int(symbol_id)), "unknown")


def _num(v) -> float | None:
    return None if v is None or (isinstance(v, float) and math.isnan(v)) else float(v)


def samples_json(hours: pd.DataFrame) -> list[dict]:
    """WeatherForecastSample objects for hours indexed by hour start (UTC), columns as the InfluxDB
    catalogue (temperature_c, irradiance_Wm2, windspeed_kmh, symbol_id)."""
    out = []
    for t, r in zip(hours.index, hours.itertuples(index=False)):
        out.append({
            "valid_at": t.strftime("%Y-%m-%dT%H:%M:%SZ"),
            "age_h": 0,
            "temperature_c": float(r.temperature_c),
            "ghi_w_m2": float(r.irradiance_Wm2),
            "wind_speed_kmh": _num(r.windspeed_kmh),
            "rain_prob_pct": None,
            "new_snowfall_cm": None,
            "sky_condition": sky_condition(r.symbol_id),
            "irradiance_variability": None,
        })
    return out


class RustModel:
    """One `pv_model_eval` process holding a set of hours; `model(block)` is the kW of each hour."""

    def __init__(self, location: tuple[float, float], hours: pd.DataFrame):
        command = shlex.split(os.environ["PV_MODEL_EVAL"]) if "PV_MODEL_EVAL" in os.environ else [str(BIN)]
        if "PV_MODEL_EVAL" not in os.environ and not BIN.exists():
            raise FileNotFoundError(f"{BIN} missing: build it (see rust_model.py)")
        self.n = len(hours)
        self.proc = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                                     bufsize=1)
        first = {"location": {"latitude_deg": location[0], "longitude_deg": location[1]},
                 "samples": samples_json(hours)}
        self.proc.stdin.write(json.dumps(first) + "\n")

    def __call__(self, block: dict) -> np.ndarray:
        self.proc.stdin.write(json.dumps(block) + "\n")
        self.proc.stdin.flush()
        line = self.proc.stdout.readline()
        if not line:
            raise RuntimeError(f"pv_model_eval ended (exit {self.proc.poll()})")
        answer = json.loads(line)
        if "error" in answer:
            raise ValueError(answer["error"])
        kw = np.asarray(answer["kw"], dtype=float)
        assert len(kw) == self.n
        return kw

    def close(self) -> None:
        self.proc.stdin.close()
        self.proc.wait()
