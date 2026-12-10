#!/usr/bin/env python3
"""Exercise budget profiles and static XCFramework layout checks."""

import json
from pathlib import Path
import plistlib
import random
import subprocess
import sys
import tempfile
import unittest


CHECKER = Path(__file__).with_name("check-size-budgets.py")
KIB = 1024
MIB = 1024 * KIB


class SizeBudgets(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def check(self, *args, status=0):
        result = subprocess.run([sys.executable, CHECKER, "--json", *args],
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, status, result.stdout + result.stderr)
        return result.stderr if status == 2 else json.loads(result.stdout)

    def test_scoped_shared_and_static_limits(self):
        for profile, suffix, shared_limit, static_limit in (
            ("linux-x86_64-core", ".so", (565, 295), (670, 308)),
            ("apple-core", ".dylib", (650, 345), (900, 390)),
        ):
            shared = self.root / ("liballblue" + suffix)
            static = self.root / "liballblue.a"
            shared.write_bytes(bytes(shared_limit[0] * KIB))
            static.write_bytes(bytes(static_limit[0] * KIB))
            rows = self.check("--profile", profile, shared, static)
            for row, limits in zip(rows, (shared_limit, static_limit)):
                self.assertEqual((row["raw_limit"], row["compressed_limit"]),
                                 tuple(limit * KIB for limit in limits))
                self.assertTrue(row["passed"])
            shared.write_bytes(random.Random(369).randbytes(shared_limit[0] * KIB))
            static.write_bytes(random.Random(369).randbytes(static_limit[0] * KIB))
            self.assertTrue(all(not row["passed"] for row in self.check(shared, static, status=1)))

    def test_aar_limit_applies_to_both_packages_in_every_profile(self):
        for package in ("allblue", "allblue-hid"):
            aar = self.root / (package + ".aar")
            aar.write_bytes(bytes(1460 * KIB))
            for profile in ("default", "linux-full", "linux-x86_64-core", "apple-core"):
                row, = self.check("--profile", profile, aar)
                self.assertEqual((row["raw_limit"], row["compressed_limit"]), (1460 * KIB, 1460 * KIB))
            aar.write_bytes(random.Random(369).randbytes(1460 * KIB))
            row, = self.check(aar, status=1)
            self.assertEqual(row["raw_bytes"], row["raw_limit"])
            self.assertGreater(row["compressed_bytes"], row["compressed_limit"])

    def test_ohos_shared_and_har_limits(self):
        for profile, raw_kib, gzip_kib in (("ohos-core", 700, 340), ("ohos-napi", 250, 120)):
            shared = self.root / f"{profile}.so"
            shared.write_bytes(bytes(raw_kib * KIB))
            row, = self.check("--profile", profile, shared)
            self.assertEqual((row["raw_limit"], row["compressed_limit"]), (raw_kib * KIB, gzip_kib * KIB))
            self.assertTrue(row["passed"])
        har = self.root / "allblue-v0.2.11-ohos-arkts.har"
        har.write_bytes(bytes(1800 * KIB))
        row, = self.check("--har", har)
        self.assertEqual((row["raw_limit"], row["compressed_limit"]), (1800 * KIB, 1800 * KIB))
        self.assertTrue(row["passed"])
        har.write_bytes(random.Random(397).randbytes(1800 * KIB))
        row, = self.check(har, status=1)
        self.assertGreater(row["compressed_bytes"], row["compressed_limit"])

    def test_apple_layout_reports_static_slices_and_rejects_missing_slice(self):
        framework = self.root / "ALLBlue.xcframework"
        libraries = []
        for platform, simulator, architectures in (
            ("ios", False, ["arm64"]),
            ("ios", True, ["arm64", "x86_64"]),
            ("macos", False, ["arm64", "x86_64"]),
        ):
            identifier = platform + "-" + "_".join(architectures) + ("-simulator" if simulator else "")
            entry = dict(LibraryIdentifier=identifier, LibraryPath="ALLBlue.framework",
                         SupportedArchitectures=architectures, SupportedPlatform=platform)
            if simulator:
                entry["SupportedPlatformVariant"] = "simulator"
            libraries.append(entry)
            binary = framework / identifier / entry["LibraryPath"] / "ALLBlue"
            binary.parent.mkdir(parents=True)
            binary.write_bytes(b"!<arch>\n" if len(architectures) == 1 else b"\xca\xfe\xba\xbe")

        plist = framework / "Info.plist"
        plist.write_bytes(plistlib.dumps(dict(AvailableLibraries=libraries)))
        row, = self.check("--profile", "apple-core", "--check-apple-layout", framework)
        self.assertEqual((row["raw_limit"], row["compressed_limit"]), (38 * MIB // 10, 157 * MIB // 100))
        self.assertEqual([entry["identifier"] for entry in row["slices"]],
                         [entry["LibraryIdentifier"] for entry in libraries])
        self.assertTrue(all(entry["zip_bytes"] > entry["raw_bytes"] for entry in row["slices"]))
        plist.write_bytes(plistlib.dumps(dict(AvailableLibraries=libraries[:-1])))
        self.assertIn("Missing device, simulator or macOS slice",
                      self.check("--check-apple-layout", framework, status=2))


if __name__ == "__main__":
    unittest.main()
