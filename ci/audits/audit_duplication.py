#!/usr/bin/env python3
"""Duplication and long-function ratchet (R-119).

Two measures over production code (Rust and TypeScript, test code excluded):

  clusters         runs of WINDOW consecutive significant lines that occur in two or more places,
                   counted per set of files they occur in
  long functions   Rust functions longer than MAX_FN_LINES lines

Test code is not measured file set by file set (a fixture refactor moves windows between sets)
but as one total of duplicated windows per directory in TEST_ROOTS, which may not grow (R-120).

The existing state is the baseline (ci/audits/audit_duplication_baseline.json). The gate fails
when a branch ADDS a cluster, GROWS one, adds a long function or lengthens one, and also when it
reduces one without recording it: a reduction must be committed with `--update` in the same branch,
so the baseline always equals the code and nothing can grow back into the freed room. It makes `one-concept-one-function` checkable instead of
remembered: run it before any VEN/UI merge, like audit_file_sizes.py.

  python ci/audits/audit_duplication.py            # check against the baseline
  python ci/audits/audit_duplication.py --update   # re-record the baseline (after reducing debt)
"""
import collections
import hashlib
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from rust_source import is_test_path, production_lines  # noqa: E402

ROOTS = ["VEN/src", "lab-core/src", "lab-forecast/src", "forecaster/src", "VTN/bff/src", "VTN/ui/src", "VEN/ui/src", "lab-ui/src"]
EXTENSIONS = (".rs", ".ts", ".tsx")
WINDOW = 8
MAX_FN_LINES = 100
TEST_ROOTS = ["VEN/src/controller/milp_planner/tests"]
BASELINE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "audit_duplication_baseline.json")

_BRACKETS_ONLY = re.compile(r"[\}\)\];,{(]*")
_FN_START = re.compile(r"^\s*(?:pub(?:\([a-z:]+\))?\s+)?(?:const\s+)?(?:async\s+)?(?:unsafe\s+)?fn\s+(\w+)")


def production_text(text, ext):
    """Rust: the text with every `#[cfg(test)]` item blanked (rust_source.production_lines); other languages
    unchanged."""
    if ext != ".rs":
        return text
    return "\n".join(production_lines(text.split("\n")))


def significant_lines(text, ext):
    """(line number, whitespace-normalised text) of every line that carries logic."""
    out = []
    in_import = False
    for number, line in enumerate(production_text(text, ext).split("\n"), 1):
        s = line.strip()
        if in_import:
            # A multi-line `import {…} from "…";` / `use a::{…};` lists names, not logic; two files
            # importing the same eight components are not a copy.
            in_import = not s.endswith(";")
            continue
        if s.startswith(("use ", "import ")):
            in_import = not s.endswith(";")
            continue
        if not s or s.startswith(("//", "*", "/*", "#[")):
            continue
        if _BRACKETS_ONLY.fullmatch(s):
            continue
        out.append((number, re.sub(r"\s+", " ", s)))
    return out


def duplicate_clusters(files):
    """{(sorted distinct file tuple): number of duplicated windows}, for windows seen in 2+ places."""
    seen = collections.defaultdict(set)
    for path, text in files.items():
        sig = significant_lines(text, os.path.splitext(path)[1])
        for k in range(len(sig) - WINDOW + 1):
            digest = hashlib.md5("\n".join(s for _, s in sig[k:k + WINDOW]).encode()).hexdigest()
            seen[digest].add((path, sig[k][0]))
    clusters = collections.Counter()
    for spots in seen.values():
        if len(spots) >= 2:
            clusters[tuple(sorted({p for p, _ in spots}))] += 1
    return dict(clusters)


def long_functions(files):
    """{"path::name": length in lines} for Rust functions over MAX_FN_LINES."""
    out = {}
    for path, text in files.items():
        if not path.endswith(".rs"):
            continue
        lines = production_text(text, ".rs").split("\n")
        i = 0
        while i < len(lines):
            m = _FN_START.match(lines[i])
            if not m:
                i += 1
                continue
            depth, opened, j = 0, False, i
            while j < len(lines):
                code = re.sub(r'"(?:\\.|[^"\\])*"', '""', lines[j].split("//")[0])
                depth += code.count("{") - code.count("}")
                opened = opened or "{" in code
                if opened and depth <= 0:
                    break
                if not opened and code.rstrip().endswith(";"):
                    break  # trait method without a body
                j += 1
            length = j - i + 1
            if opened and length > MAX_FN_LINES:
                out[f"{path}::{m.group(1)}"] = length
            i = j + 1
    return out


def duplicated_windows(files):
    """Total duplicated windows in `files`: the one number test directories are held to."""
    return sum(duplicate_clusters(files).values())


def regressions(clusters, long_fns, baseline, test_windows=None):
    out = []
    for files, count in sorted(clusters.items()):
        before = baseline["clusters"].get("|".join(files), 0)
        if count > before:
            what = "new duplicated code" if before == 0 else f"duplication grew {before} -> {count} windows"
            out.append(f"{what}: {' | '.join(files)}")
    for name, length in sorted(long_fns.items()):
        before = baseline["long_functions"].get(name, 0)
        if length > before:
            what = f"new function over {MAX_FN_LINES} lines" if before == 0 else f"function grew {before} -> {length} lines"
            out.append(f"{what}: {name}")
    tracked = baseline.get("test_duplicated_windows", {})
    for directory, count in sorted((test_windows or {}).items()):
        if directory in tracked and count > tracked[directory]:
            out.append(f"test fixtures duplicated more, {tracked[directory]} -> {count} windows: {directory}")
    return out


def unrecorded_improvements(clusters, long_fns, baseline, test_windows=None):
    """Every baseline entry the code now beats. A reduction left out of the baseline is room a
    later branch could silently refill, so the gate fails until `--update` records it."""
    out = []
    current = {"|".join(k): v for k, v in clusters.items()}
    for key, before in sorted(baseline["clusters"].items()):
        if current.get(key, 0) < before:
            out.append(f"duplication fell {before} -> {current.get(key, 0)} windows: {key.replace('|', ' | ')}")
    for name, before in sorted(baseline["long_functions"].items()):
        if long_fns.get(name, 0) < before:
            out.append(f"function shrank {before} -> {long_fns.get(name, 0)} lines: {name}")
    for directory, before in sorted(baseline.get("test_duplicated_windows", {}).items()):
        now = (test_windows or {}).get(directory)
        if now is not None and now < before:
            out.append(f"test fixtures duplicated less, {before} -> {now} windows: {directory}")
    return out


def collect(root="."):
    files = {}
    for base in ROOTS:
        for directory, dirs, names in os.walk(os.path.join(root, base)):
            dirs[:] = [d for d in dirs if d != "node_modules"]
            for name in names:
                path = os.path.join(directory, name).replace("\\", "/")
                rel = os.path.relpath(path, root).replace("\\", "/")
                if name.endswith(EXTENSIONS) and not is_test_path(rel):
                    with open(path, encoding="utf-8", errors="ignore") as f:
                        files[rel] = f.read()
    return files


def collect_tests(directory, root="."):
    """Every Rust file under one test directory, whole (no production cut)."""
    files = {}
    for base, _, names in os.walk(os.path.join(root, directory)):
        for name in names:
            if name.endswith(".rs"):
                path = os.path.join(base, name).replace("\\", "/")
                with open(path, encoding="utf-8", errors="ignore") as f:
                    files[os.path.relpath(path, root).replace("\\", "/")] = f.read()
    return files


def main(argv):
    files = collect()
    clusters, long_fns = duplicate_clusters(files), long_functions(files)
    test_windows = {d: duplicated_windows(collect_tests(d)) for d in TEST_ROOTS}
    current = {
        "clusters": {"|".join(k): v for k, v in sorted(clusters.items())},
        "long_functions": dict(sorted(long_fns.items())),
        "test_duplicated_windows": test_windows,
    }
    if "--update" in argv:
        with open(BASELINE, "w", encoding="utf-8", newline="\n") as f:
            json.dump(current, f, indent=1)
            f.write("\n")
        print(f"baseline written: {len(current['clusters'])} clusters, {len(current['long_functions'])} long functions, "
              f"test windows {test_windows}")
        return 0
    with open(BASELINE, encoding="utf-8") as f:
        baseline = json.load(f)
    bad = regressions(clusters, long_fns, baseline, test_windows)
    for line in bad:
        print("FAIL", line)
    if bad:
        print("Consolidate the copy (one-concept-one-function) or split the function; if the growth is "
              "justified, run --update and say why in the commit message.")
        return 1
    stale = unrecorded_improvements(clusters, long_fns, baseline, test_windows)
    for line in stale:
        print("STALE", line)
    if stale:
        print("The baseline is behind the code. Run --update and commit the baseline with this branch, "
              "so the reduction cannot grow back.")
        return 1
    print(f"OK    duplication: {len(current['clusters'])} clusters and {len(current['long_functions'])} "
          f"long functions, none added or grown against the baseline; test windows {test_windows}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
