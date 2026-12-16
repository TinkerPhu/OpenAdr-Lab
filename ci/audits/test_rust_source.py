#!/usr/bin/env python3
"""Tests for rust_source.py — run: python -m unittest ci/audits/test_rust_source.py"""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(__file__))
import rust_source  # noqa: E402


def lines(text):
    return text.split("\n")


class IsTestPath(unittest.TestCase):
    def test_is_test_path_a_tests_directory(self):
        self.assertTrue(rust_source.is_test_path("VEN/src/controller/milp_planner/tests/golden.rs"))

    def test_is_test_path_a_tests_rs_module_file(self):
        self.assertTrue(rust_source.is_test_path("VEN/src/simulator/tests.rs"))

    def test_is_test_path_a_suffixed_test_module(self):
        self.assertTrue(rust_source.is_test_path("VEN/src/services/planning/gate_frozen_tests.rs"))

    def test_is_test_path_shared_test_support(self):
        self.assertTrue(rust_source.is_test_path("VEN/src/services/test_support/mocks.rs"))

    def test_is_test_path_ui_test_files(self):
        self.assertTrue(rust_source.is_test_path("VEN/ui/src/pages/Events.test.tsx"))
        self.assertTrue(rust_source.is_test_path("lab-ui/src/testUtils/render.tsx"))
        self.assertTrue(rust_source.is_test_path("VEN/ui/src/__tests__/a.ts"))

    def test_is_test_path_windows_separators(self):
        self.assertTrue(rust_source.is_test_path("VEN\\src\\simulator\\tests.rs"))

    def test_is_test_path_production_files(self):
        for path in ("VEN/src/simulator/mod.rs", "VEN/src/routes/timeline.rs", "lab-forecast/src/far_pv.rs",
                     "VEN/src/entities/test_window.rs"):
            self.assertFalse(rust_source.is_test_path(path), path)


class ProductionLines(unittest.TestCase):
    def test_production_lines_blanks_an_inline_test_module(self):
        out = rust_source.production_lines(lines("let a = 1;\n#[cfg(test)]\nmod tests {\n let b = 2;\n}\n"))
        self.assertEqual([l for l in out if l.strip()], ["let a = 1;"])

    def test_production_lines_keeps_code_after_a_test_only_item(self):
        text = "fn a() {}\n#[cfg(test)]\nfn helper() {\n  1\n}\nfn b() {\n  2\n}\n"
        kept = [l for l in rust_source.production_lines(lines(text)) if l.strip()]
        self.assertEqual(kept, ["fn a() {}", "fn b() {", "  2", "}"])

    def test_production_lines_skips_only_a_bodiless_test_module_declaration(self):
        text = "#[cfg(test)]\nmod tests;\n\nfn kept() {\n  1\n}\n"
        kept = [l for l in rust_source.production_lines(lines(text)) if l.strip()]
        self.assertEqual(kept, ["fn kept() {", "  1", "}"])

    def test_production_lines_skips_further_attributes_on_the_test_item(self):
        text = "#[cfg(test)]\n#[allow(dead_code)]\nconst X: u8 = 1;\nfn kept() {}\n"
        kept = [l for l in rust_source.production_lines(lines(text)) if l.strip()]
        self.assertEqual(kept, ["fn kept() {}"])

    def test_production_lines_keeps_line_numbers(self):
        out = rust_source.production_lines(lines("a\n#[cfg(test)]\nmod t {\n}\nb"))
        self.assertEqual(len(out), 5)
        self.assertEqual(out[4], "b")


if __name__ == "__main__":
    unittest.main()
