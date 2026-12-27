"""Horizon profile of the PV field from a terrain/surface height model (T-OL-04 job 2).

Input: an .npz with near/mid/far vertex arrays in house coordinates (x along the house axis at true
azimuth `az`, y = x rotated 90 deg left, z metres above the house floor), as written by the house
project's terrain builder. Output: the obstacle elevation [deg] per true azimuth (1 deg bins), for
each of a few points spread over the panel field, as CSV; `band_from_csv` turns it into the model's
5-deg low/high band (the profile's `horizon:` block). No coordinates are read or written.

    python horizon.py <terrain.npz> <out.csv> --field x0 x1 y0 y1 --z-ridge Z --ridge-y Y --tilt T
"""
import argparse

import numpy as np


def field_points(x0, x1, y0, y1, ridge_y, z_ridge, tilt_deg, n=3):
    """Points on the panel plane: z falls from the ridge with the panel tilt."""
    xs, ys = np.linspace(x0, x1, n), np.linspace(y0, y1, n)
    return [(x, y, z_ridge - abs(y - ridge_y) * np.tan(np.radians(tilt_deg)) + 0.15) for x in xs for y in ys]


def horizon(verts, az_house, p, min_dist=2.0):
    dx, dy, dz = verts[:, 0] - p[0], verts[:, 1] - p[1], verts[:, 2] - p[2]
    r = np.hypot(dx, dy)
    ok = r > min_dist
    taz = (az_house + np.degrees(np.arctan2(-dy[ok], dx[ok]))) % 360
    el = np.degrees(np.arctan2(dz[ok], r[ok]))
    out = np.full(360, -90.0)
    np.maximum.at(out, np.floor(taz).astype(int) % 360, el)
    return out


def band(profile: np.ndarray, step_deg: int = 5) -> tuple[list[float], list[float]]:
    """The model's horizon (lab-forecast `PvHorizon`): per `step_deg` azimuth band from north, the lowest
    and the highest obstacle elevation over every field point and every 1-deg bin in the band. The model
    shades the field linearly between them. `profile`: points x 360 elevations."""
    low, high = [], []
    for start in range(0, 360, step_deg):
        v = profile[:, start:start + step_deg]
        low.append(round(float(max(v.min(), 0.0)), 2))
        high.append(round(float(max(v.max(), 0.0)), 2))
    return low, high


def band_from_csv(path) -> tuple[list[float], list[float]]:
    """`band` of a horizon CSV written by `main` (columns p0..pN)."""
    import pandas as pd

    df = pd.read_csv(path, index_col="azimuth_deg").sort_index()
    pts = [c for c in df.columns if c.startswith("p")]
    return band(df[pts].to_numpy().T)


def main():
    a = argparse.ArgumentParser()
    a.add_argument("npz"), a.add_argument("out")
    a.add_argument("--field", nargs=4, type=float, required=True)
    a.add_argument("--ridge-y", type=float, required=True)
    a.add_argument("--z-ridge", type=float, required=True)
    a.add_argument("--tilt", type=float, required=True)
    o = a.parse_args()
    z = np.load(o.npz)
    verts = np.concatenate([z[k + "_v"] for k in ("near", "mid", "far")]).astype(np.float64)
    pts = field_points(*o.field, o.ridge_y, o.z_ridge, o.tilt)
    rows = np.array([horizon(verts, float(z["az"]), p) for p in pts])
    with open(o.out, "w") as f:
        f.write("azimuth_deg," + ",".join(f"p{i}" for i in range(len(pts))) + ",min,mean,max\n")
        for az in range(360):
            v = rows[:, az]
            f.write(f"{az}," + ",".join(f"{x:.2f}" for x in v) + f",{v.min():.2f},{v.mean():.2f},{v.max():.2f}\n")
    print("points", [tuple(round(c, 2) for c in p) for p in pts])


if __name__ == "__main__":
    main()
