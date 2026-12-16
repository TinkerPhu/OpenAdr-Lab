#!/usr/bin/env python3
"""What the audits count as test code: the one rule for "is this file a test" and "which lines are tests".

Every audit in ci/audits reads production code through these two functions, so a file or block that one
audit treats as a test is a test for all of them.
"""
import re

_TEST_DIRS = {"tests", "__tests__", "test_support", "testUtils"}
_ATTRIBUTE = re.compile(r"^\s*#\[")


def is_test_path(path):
    """True for a file that only builds under test: anything below a `tests/`, `__tests__/`, `test_support/` or
    `testUtils/` directory, a module file named `tests.rs` or `*_tests.rs` (declared `#[cfg(test)] mod ...;` by its
    parent), and a UI `*.test.*` file."""
    parts = path.replace("\\", "/").split("/")
    name = parts[-1]
    return (
        any(p in _TEST_DIRS for p in parts[:-1])
        or name == "tests.rs"
        or name.endswith("_tests.rs")
        or ".test." in name
    )


def _item_end(lines, start):
    """Index of the last line of the item that starts at or after `start` (after its attributes): the line with
    its `;` when that comes before any `{`, else the line that balances its braces."""
    j = start
    while j < len(lines) and _ATTRIBUTE.match(lines[j]) and lines[j].rstrip().endswith("]"):
        j += 1
    depth = 0
    opened = False
    while j < len(lines):
        for ch in lines[j]:
            if ch == "{":
                depth += 1
                opened = True
            elif ch == "}":
                depth -= 1
            elif ch == ";" and not opened:
                return j
        if opened and depth <= 0:
            return j
        j += 1
    return len(lines) - 1


def production_lines(lines):
    """`lines` of one Rust file with every `#[cfg(test)]` item (its attributes and its body, or just the declaration
    of a bodiless `mod tests;`) replaced by an empty line, so line numbers stay those of the file."""
    out = list(lines)
    i = 0
    while i < len(out):
        if out[i].strip().startswith("#[cfg(test)]"):
            end = _item_end(out, i + 1)
            for k in range(i, end + 1):
                out[k] = ""
            i = end + 1
        else:
            i += 1
    return out
