#!/usr/bin/env python3
"""File-size cap audit for every Rust crate of this project (R-157).

Caps, in production lines per file (CAPS below; the most specific directory wins):
  - VEN/src/tasks/  : 200 (the adapters' task loops stay thin)
  - VEN/src/, VTN/bff/src/, lab-core/src/, lab-forecast/src/, forecaster/src/ : 500

`openleadr-rs/` is not measured: it is the vendored upstream OpenADR library, maintained to upstream's
conventions and changed here only through upstream PRs.

"Production lines" = non-blank lines outside test code, as `rust_source` defines it
(`production_lines` for `#[cfg(test)]` items, `is_test_path` for whole test files).

ALLOWLIST holds files accepted as an exception: cohesive dispatch/glue code where a line-count-driven
split would hurt navigability more than it helps. It is empty; re-justify any entry in the debt register
before adding it.

  python ci/audits/audit_file_sizes.py      # from the repo root
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rust_source import is_test_path, production_lines  # noqa: E402

CAPS = [
    ("VEN/src/tasks", 200),
    ("VEN/src", 500),
    ("VTN/bff/src", 500),
    ("lab-core/src", 500),
    ("lab-forecast/src", 500),
    ("forecaster/src", 500),
]

ALLOWLIST = set()


def count_production_lines(path):
    with open(path, "r", encoding="utf-8") as f:
        lines = f.readlines()
    return sum(1 for line in production_lines(lines) if line.strip() != "")


def cap_for(rel):
    """(directory, cap) of the most specific CAPS entry containing `rel`, or None."""
    matches = [(d, c) for d, c in CAPS if rel.startswith(d + "/")]
    return max(matches, key=lambda m: len(m[0])) if matches else None


def failures(root="."):
    """[(path, production lines, cap)] for every file over its cap, paths relative with '/'."""
    out = []
    seen = set()
    for directory, _ in CAPS:
        for base, _, names in os.walk(os.path.join(root, directory)):
            for name in names:
                if not name.endswith(".rs"):
                    continue
                rel = os.path.relpath(os.path.join(base, name), root).replace("\\", "/")
                if rel in seen or is_test_path(rel) or rel in ALLOWLIST:
                    continue
                seen.add(rel)
                _, cap = cap_for(rel)
                n = count_production_lines(os.path.join(root, rel))
                if n > cap:
                    out.append((rel, n, cap))
    return sorted(out)


def main():
    bad = failures()
    if bad:
        print("FILE SIZE AUDIT FAILED:")
        for path, n, cap in bad:
            print(f"  {path}: {n} lines (cap: {cap}, {cap_for(path)[0]}/)")
        sys.exit(2)
    dirs = ", ".join(f"{d}/ <={c}" for d, c in CAPS)
    print(f"FILE SIZE AUDIT PASSED: {dirs} production lines (excluding #[cfg(test)] blocks, "
          "test-only paths, and the documented allowlist).")
    sys.exit(0)


if __name__ == "__main__":
    main()
