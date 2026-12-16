#!/usr/bin/env python3
"""File-size cap audit for VEN/src/.

Caps (per .claude/CLAUDE.md):
  - VEN/src/tasks/  : 200 production lines
  - VEN/src/ (rest) : 500 production lines

"Production lines" = non-blank lines outside test code, as `rust_source` defines it
(`production_lines` for `#[cfg(test)]` items, `is_test_path` for whole test files).

ALLOWLIST holds files accepted as an exception to the 500-line cap: cohesive
dispatch/glue code where a line-count-driven split would hurt navigability more
than it helps (see docs/plans/review_items_resolution_strategy.md R4). Keep this
list short and re-justify each entry there before adding to it.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rust_source import is_test_path, production_lines  # noqa: E402

ALLOWLIST = set()


def count_production_lines(path):
    try:
        with open(path, 'r', encoding='utf-8') as f:
            lines = f.readlines()
    except Exception as e:
        print(f"SKIP {path}: {e}")
        return 0
    stripped = production_lines(lines)
    prod_lines = sum(1 for l in stripped if l.strip() != '')
    return prod_lines


def audit_dir(base, cap, skip_test_paths=True):
    """Return list of (path, line_count) exceeding cap, honoring ALLOWLIST."""
    failures = []
    if not os.path.isdir(base):
        return failures
    for root, dirs, files in os.walk(base):
        for fn in files:
            if not fn.endswith('.rs'):
                continue
            path = os.path.join(root, fn)
            if skip_test_paths and is_test_path(path):
                continue
            if path in ALLOWLIST:
                continue
            n = count_production_lines(path)
            if n > cap:
                failures.append((path, n))
    return failures


def main():
    tasks_base = os.path.join('VEN', 'src', 'tasks')
    src_base = os.path.join('VEN', 'src')
    if not os.path.isdir(src_base):
        print(f"No VEN/src directory found at {src_base}; skipping audit (0 files)")
        sys.exit(0)

    tasks_failures = audit_dir(tasks_base, 200)

    # VEN/src/ cap applies to everything except tasks/ (which has its own, tighter
    # cap and is checked separately above).
    src_failures = []
    for root, dirs, files in os.walk(src_base):
        if os.path.commonpath([root, tasks_base]) == tasks_base or root.startswith(
            tasks_base + os.sep
        ):
            continue
        for fn in files:
            if not fn.endswith('.rs'):
                continue
            path = os.path.join(root, fn)
            if is_test_path(path) or path in ALLOWLIST:
                continue
            n = count_production_lines(path)
            if n > 500:
                src_failures.append((path, n))

    failures = tasks_failures + src_failures
    if failures:
        print("FILE SIZE AUDIT FAILED:")
        for p, n in tasks_failures:
            print(f"  {p}: {n} lines (cap: 200, VEN/src/tasks/)")
        for p, n in src_failures:
            print(f"  {p}: {n} lines (cap: 500, VEN/src/)")
        sys.exit(2)
    else:
        print(
            "FILE SIZE AUDIT PASSED: VEN/src/tasks/ <=200 and VEN/src/ (rest) <=500 "
            "production lines (excluding #[cfg(test)] blocks, test-only paths, and "
            "the documented allowlist)."
        )
        sys.exit(0)


if __name__ == '__main__':
    main()
