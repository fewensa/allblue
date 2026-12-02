#!/usr/bin/env python3
"""Regression tests for staged release validation and publishing helpers."""
import contextlib
import importlib.util
import io
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

SCRIPTS = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS / "release"))


def load(name):
    spec = importlib.util.spec_from_file_location(name, SCRIPTS / (name + ".py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


import catalog
import inspect_packages as inspect
import stage
import live
verify = load("verify-published-release")
fixtures = load("test-resolver-faults")
V = "0.1.0"


class Packages(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.dist = self.root / "release-dist"

    def test_workspace_rewrite(self):
        path = self.root / "package.json"
        doc = {"version": V, "dependencies": {"@allbluex/core": "workspace:*", "tar": "^7"}}
        path.write_text(json.dumps(doc))
        self.assertEqual(json.loads(stage.rewrite_manifest(path, V))["dependencies"],
                         {"@allbluex/core": V, "tar": "^7"})
        doc["unexpected"] = "workspace:*"
        path.write_text(json.dumps(doc))
        with self.assertRaisesRegex(ValueError, "Unresolved"):
            stage.rewrite_manifest(path, V)

    def test_distribution_and_platform_staging(self):
        with contextlib.redirect_stdout(io.StringIO()):
            fixtures.manifests(self.dist)
        inspect.release_dist(self.dist, V)
        target = "windows-i686"
        name, data = catalog.member(self.dist, "allblue-hid", V, target)
        self.assertEqual(name, "allblue_hid.dll")
        self.assertTrue(data)
        path = self.dist / catalog.asset_name("allblue-hid", V, target)
        path.write_bytes(b"corrupt")
        with self.assertRaisesRegex(ValueError, "integrity mismatch"):
            inspect.release_dist(self.dist, V)

    def test_addon_architecture(self):
        data = bytearray(64)
        data[:6] = b"\x7fELF\x02\x01"
        struct.pack_into("<HH", data, 16, 3, 183)
        inspect.addon(data, "linux-arm64")
        with self.assertRaisesRegex(ValueError, "architecture"):
            inspect.addon(data, "linux-x64")

    def test_sixth_prebuild_required(self):
        with self.assertRaisesRegex(ValueError, "missing"):
            inspect.prebuilds(self.root)

    def test_withdrawn_crate(self):
        with patch.object(live, "metadata", return_value={"yanked": True, "name": "allblue"}):
            with self.assertRaisesRegex(ValueError, "yanked"):
                live.crate("allblue", V)

    def test_retry_only_failed_checks(self):
        from unittest.mock import Mock
        stable = Mock()
        eventual = Mock(side_effect=[ValueError("not indexed"), None])
        with patch.object(verify.time, "sleep"):
            results, success = verify.verify([("stable", stable), ("eventual", eventual)], True)
        self.assertTrue(success)
        self.assertEqual(results["eventual"], "Passed")
        stable.assert_called_once()
        self.assertEqual(eventual.call_count, 2)

    def test_cli_reports_missing_artifacts(self):
        summary = self.root / "summary.md"
        result = subprocess.run([sys.executable, SCRIPTS / "verify-published-release.py", "--dry-run",
                                 "--version", V, "--artifacts", self.root, "--summary-file", summary],
                                text=True, capture_output=True)
        self.assertEqual(result.returncode, 1)
        self.assertEqual(summary.read_text(), result.stdout)
        self.assertIn("| Release archives |", result.stdout)
        self.assertIn("| NuGet |", result.stdout)


if __name__ == "__main__":
    unittest.main()
