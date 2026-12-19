#!/usr/bin/env python3
"""Tests for audit_file_sizes.py — run: python -m unittest ci/audits/test_audit_file_sizes.py"""
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(__file__))
import audit_file_sizes as sizes  # noqa: E402


def write(root, rel, lines):
    path = os.path.join(root, *rel.split("/"))
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write("\n".join(f"let x{i} = {i};" for i in range(lines)) + "\n")


class Caps(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = self.tmp.name

    def tearDown(self):
        self.tmp.cleanup()

    def over(self):
        return {path for path, _, _ in sizes.failures(self.root)}

    def test_every_project_crate_is_capped_at_500(self):
        for crate in ("VEN/src", "VTN/bff/src", "lab-core/src", "lab-forecast/src", "forecaster/src"):
            write(self.root, f"{crate}/big.rs", 501)
            write(self.root, f"{crate}/fine.rs", 500)
        self.assertEqual(
            self.over(),
            {"VEN/src/big.rs", "VTN/bff/src/big.rs", "lab-core/src/big.rs",
             "lab-forecast/src/big.rs", "forecaster/src/big.rs"},
        )

    def test_ven_tasks_keep_their_tighter_cap(self):
        write(self.root, "VEN/src/tasks/loop.rs", 201)
        write(self.root, "VEN/src/tasks/short.rs", 200)
        self.assertEqual(self.over(), {"VEN/src/tasks/loop.rs"})
        self.assertEqual(sizes.failures(self.root)[0][2], 200)

    def test_the_vendored_upstream_crate_is_not_measured(self):
        write(self.root, "openleadr-rs/openleadr-vtn/src/huge.rs", 2000)
        self.assertEqual(self.over(), set())

    def test_test_code_does_not_count(self):
        write(self.root, "VTN/bff/src/tests/fixtures.rs", 900)
        self.assertEqual(self.over(), set())


if __name__ == "__main__":
    unittest.main()
