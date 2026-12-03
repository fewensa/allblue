"""Regression tests for resumable hosted release publication."""
import base64
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent / "release"))
import catalog
import registries
import stage


VERSION = "0.2.2"
NAME = "@allbluex/core"
CONFLICT = "npm error TLOG_CREATE_ENTRY_ERROR 409: an equivalent entry already exists in the transparency log\n"


class Process:
    def __init__(self, output, status):
        self.stdout = io.StringIO(output)
        self.status = status

    def __enter__(self):
        return self

    def __exit__(self, *_):
        pass

    def wait(self):
        return self.status


class ReleaseRecoveryTests(unittest.TestCase):
    def test_dart_wave_waits_for_archive_and_fresh_hosted_resolution(self):
        with patch.object(registries, "dart_ready", side_effect=[False, True, True]), \
             patch.object(registries, "dart_resolves", side_effect=[False, True]) as resolves, \
             patch.object(registries.time, "sleep") as sleep:
            registries.wait_wave("dart", ("allblue_core",), VERSION)
        self.assertEqual(resolves.call_count, 2)
        self.assertEqual(sleep.call_count, 2)

    def test_dart_archive_missing_after_index_is_not_ready(self):
        row = {"pubspec": {"name": "allblue_core"}, "archive_url": "https://pub.dev/archive"}
        error = catalog.HTTPError(row["archive_url"], 404, "not found", {}, None)
        with patch.object(registries, "metadata", return_value=row), patch.object(registries, "fetch", side_effect=error):
            self.assertIs(registries.dart_ready("allblue_core", VERSION), False)

    def test_flutter_wave_uses_fresh_flutter_resolver_and_exact_versions(self):
        def resolver(args, **kwargs):
            self.assertEqual(args, ["flutter", "pub", "get"])
            self.assertIn("pub-cache", kwargs["env"]["PUB_CACHE"])
            spec = (kwargs["cwd"] / "pubspec.yaml").read_text()
            self.assertIn("allblue_flutter: 0.2.2", spec)
            self.assertIn("allblue_ble: 0.2.2", spec)
            self.assertIn("sdk: flutter", spec)
            return subprocess.CompletedProcess(args, 0, "Resolving dependencies")

        with patch.object(registries.subprocess, "run", side_effect=resolver):
            self.assertTrue(registries.dart_resolves(("allblue_ble", "allblue_flutter"), VERSION))
        with patch.object(registries, "dart_ready", return_value=True), \
             patch.object(registries, "dart_resolves", side_effect=[False, True]) as resolves, \
             patch.object(registries.time, "sleep"):
            registries.wait_wave("dart", ("allblue_ble", "allblue_flutter"), VERSION)
        self.assertEqual(resolves.call_count, 2)

    def test_core_wave_probes_flutter_before_downstream_publish(self):
        with patch.object(registries, "dart_resolves_with", return_value=True) as probe:
            self.assertTrue(registries.dart_resolves(("allblue_core", "allblue_hid"), VERSION))
        self.assertEqual([call.args[0] for call in probe.call_args_list], ["dart", "flutter"])

    def test_dart_partial_publish_resumes_only_missing_versions(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for wave in catalog.DART:
                for pkg in wave:
                    path = root / "dart/packages" / pkg
                    path.mkdir(parents=True)
                    (path / "pubspec.yaml").write_text(f"name: {pkg}\nversion: {VERSION}\n")
            published = {"allblue_core", "allblue_hid", "allblue_ble"}
            calls = []
            with patch.object(registries, "dart_ready", side_effect=lambda pkg, _: True if pkg in published else None), \
                 patch.object(registries, "wait_wave") as wait, \
                 patch.object(registries, "run", side_effect=lambda *args, **kw: calls.append((args, kw))):
                registries.publish("dart", VERSION, False, root)
            self.assertEqual([kw["cwd"].name for _, kw in calls],
                             [pkg for wave in catalog.DART for pkg in wave if pkg not in published])
            self.assertEqual(len({kw["env"]["PUB_CACHE"] for _, kw in calls}), len(calls))
            self.assertEqual(wait.call_count, len(catalog.DART))

    def test_dart_indexed_version_waits_for_archive_without_republish(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for wave in catalog.DART:
                for pkg in wave:
                    path = root / "dart/packages" / pkg
                    path.mkdir(parents=True)
                    (path / "pubspec.yaml").write_text(f"name: {pkg}\nversion: {VERSION}\n")
            with patch.object(registries, "dart_ready", return_value=False), \
                 patch.object(registries, "wait_wave") as wait, \
                 patch.object(registries, "run") as publish:
                registries.publish("dart", VERSION, False, root)
            publish.assert_not_called()
            self.assertGreater(wait.call_count, len(catalog.DART))

    def test_dart_readiness_exhaustion_is_bounded(self):
        with patch.object(registries, "dart_ready", return_value=None), \
             patch.object(registries.time, "monotonic", side_effect=[0, 721]), \
             patch.object(registries.time, "sleep"):
            with self.assertRaisesRegex(TimeoutError, "downloadable and resolvable"):
                registries.wait_wave("dart", ("allblue_core",), VERSION)

    def test_npm_existing_package_requires_artifact_and_matching_provenance(self):
        with tempfile.TemporaryDirectory() as temp:
            tarball = Path(temp) / "core.tgz"
            tarball.write_bytes(b"published tarball")
            digest = hashlib.sha512(tarball.read_bytes()).digest()
            subject = {"name": "pkg:npm/%40allbluex/core@0.2.2", "digest": {"sha512": digest.hex()}}
            statement = {"subject": [subject]}
            entry = {"predicateType": "https://slsa.dev/provenance/v1", "bundle": {"dsseEnvelope": {
                "payload": base64.b64encode(json.dumps(statement).encode()).decode()}}}
            row = {"name": NAME, "version": VERSION, "dist": {
                "integrity": "sha512-" + base64.b64encode(digest).decode(),
                "tarball": "https://registry.npmjs.org/core.tgz", "attestations": {"url": "https://registry.npmjs.org/attest"}}}
            with patch.object(stage, "metadata", return_value=row), \
                 patch.object(stage, "fetch", side_effect=[tarball.read_bytes(), json.dumps({"attestations": [entry]}).encode()]):
                self.assertTrue(stage.npm_published(NAME, VERSION, tarball))
            with patch.object(stage, "metadata", return_value=row), \
                 patch.object(stage, "fetch", side_effect=[tarball.read_bytes(), b'{"attestations": []}']):
                self.assertIs(stage.npm_published(NAME, VERSION, tarball), False)
            publish_only = {"predicateType": "https://github.com/npm/attestation/tree/main/specs/publish/v0.1"}
            diagnostic = {}
            with patch.object(stage, "metadata", return_value=row), \
                 patch.object(stage, "fetch", side_effect=[tarball.read_bytes(),
                     json.dumps({"attestations": [publish_only]}).encode()]):
                self.assertIs(stage.npm_published(NAME, VERSION, tarball, diagnostic), False)
            self.assertIn("SLSA attestation is not indexed", diagnostic["state"])
            wrong = json.loads(json.dumps(entry))
            wrong["bundle"]["dsseEnvelope"]["payload"] = base64.b64encode(
                json.dumps({"subject": []}).encode()).decode()
            with patch.object(stage, "metadata", return_value=row), \
                 patch.object(stage, "fetch", side_effect=[tarball.read_bytes(), json.dumps({"attestations": [wrong]}).encode()]):
                with self.assertRaisesRegex(ValueError, "Missing matching npm provenance"):
                    stage.npm_published(NAME, VERSION, tarball)

    def test_npm_metadata_readback_bypasses_cached_404_url(self):
        urls = []

        def fetched(url):
            urls.append(url)
            return b'{"name":"@allbluex/core","version":"0.2.2"}'

        with patch.object(catalog, "fetch", side_effect=fetched), \
             patch.object(catalog.time, "time_ns", side_effect=[100, 101]):
            catalog.metadata("npm", NAME, VERSION)
            catalog.metadata("npm", NAME, VERSION)
        self.assertNotEqual(urls[0], urls[1])
        self.assertTrue(urls[0].endswith("?allblue_readback=100"))

    def test_npm_tarball_readback_404_is_pending(self):
        with tempfile.TemporaryDirectory() as temp:
            tarball = Path(temp) / "core.tgz"
            tarball.write_bytes(b"published tarball")
            digest = hashlib.sha512(tarball.read_bytes()).digest()
            row = {"name": NAME, "version": VERSION, "dist": {
                "integrity": "sha512-" + base64.b64encode(digest).decode(),
                "tarball": "https://registry.npmjs.org/core.tgz", "attestations": {"url": "https://registry.npmjs.org/attest"}}}
            error = catalog.HTTPError(row["dist"]["tarball"], 404, "not found", {}, None)
            diagnostic = {}
            with patch.object(stage, "metadata", return_value=row), \
                 patch.object(stage, "fetch", side_effect=error):
                self.assertIs(stage.npm_published(NAME, VERSION, tarball, diagnostic), False)
            self.assertIn("tarball is not downloadable", diagnostic["state"])

    def test_npm_attestation_readback_404_is_pending(self):
        with tempfile.TemporaryDirectory() as temp:
            tarball = Path(temp) / "core.tgz"
            tarball.write_bytes(b"published tarball")
            digest = hashlib.sha512(tarball.read_bytes()).digest()
            row = {"name": NAME, "version": VERSION, "dist": {
                "integrity": "sha512-" + base64.b64encode(digest).decode(),
                "tarball": "https://registry.npmjs.org/core.tgz", "attestations": {"url": "https://registry.npmjs.org/attest"}}}
            error = catalog.HTTPError(row["dist"]["attestations"]["url"], 404, "not found", {}, None)
            diagnostic = {}
            with patch.object(stage, "metadata", return_value=row), \
                 patch.object(stage, "fetch", side_effect=[tarball.read_bytes(), error]):
                self.assertIs(stage.npm_published(NAME, VERSION, tarball, diagnostic), False)
            self.assertIn("attestation is not indexed", diagnostic["state"])

    def test_npm_registry_auth_error_is_hard_failure(self):
        with tempfile.TemporaryDirectory() as temp:
            tarball = Path(temp) / "core.tgz"
            tarball.write_bytes(b"x")
            error = catalog.HTTPError("https://registry.npmjs.org/core", 403, "forbidden", {}, None)
            with patch.object(stage, "metadata", side_effect=error), \
                 patch.object(stage.subprocess, "Popen") as publish:
                with self.assertRaises(catalog.HTTPError):
                    stage.publish_npm(NAME, VERSION, tarball, Path(temp))
            publish.assert_not_called()

    def test_npm_exact_readback_converges_through_metadata_tarball_and_attestation(self):
        with tempfile.TemporaryDirectory() as temp:
            tarball = Path(temp) / "core.tgz"
            tarball.write_bytes(b"published tarball")
            digest = hashlib.sha512(tarball.read_bytes()).digest()
            row = {"name": NAME, "version": VERSION, "dist": {
                "integrity": "sha512-" + base64.b64encode(digest).decode(),
                "tarball": "https://registry.npmjs.org/core.tgz", "attestations": {"url": "https://registry.npmjs.org/attest"}}}
            subject = {"name": "pkg:npm/%40allbluex/core@0.2.2", "digest": {"sha512": digest.hex()}}
            provenance = {"attestations": [{"predicateType": "https://slsa.dev/provenance/v1", "bundle": {
                "dsseEnvelope": {"payload": base64.b64encode(json.dumps({"subject": [subject]}).encode()).decode()}}}]}
            missing_tar = catalog.HTTPError(row["dist"]["tarball"], 404, "not found", {}, None)
            missing_attest = catalog.HTTPError(row["dist"]["attestations"]["url"], 404, "not found", {}, None)
            states = []
            with patch.object(stage, "metadata", side_effect=[None, row, row, row]), \
                 patch.object(stage, "fetch", side_effect=[missing_tar, tarball.read_bytes(), missing_attest,
                                                          tarball.read_bytes(), json.dumps(provenance).encode()]):
                for _ in range(4):
                    diagnostic = {}
                    states.append((stage.npm_published(NAME, VERSION, tarball, diagnostic), diagnostic["state"]))
            self.assertEqual([state for state, _ in states], [None, False, False, True])
            self.assertIn("metadata is not indexed", states[0][1])
            self.assertIn("tarball is not downloadable", states[1][1])
            self.assertIn("attestation is not indexed", states[2][1])
            self.assertIn("verified tarball and SLSA", states[3][1])

    def test_npm_readback_digest_mismatch_is_hard_failure(self):
        with tempfile.TemporaryDirectory() as temp:
            tarball = Path(temp) / "core.tgz"
            tarball.write_bytes(b"expected")
            row = {"name": NAME, "version": VERSION, "dist": {
                "integrity": "sha512-" + base64.b64encode(hashlib.sha512(b"different").digest()).decode()}}
            with patch.object(stage, "metadata", return_value=row):
                with self.assertRaisesRegex(ValueError, "Published npm tarball differs"):
                    stage.npm_published(NAME, VERSION, tarball)

    def test_npm_conflict_with_absent_package_retries_and_verifies(self):
        with tempfile.TemporaryDirectory() as temp:
            tarball = Path(temp) / "core.tgz"
            tarball.write_bytes(b"x")
            with patch.object(stage, "npm_published", side_effect=[None, None, None, True]), \
                 patch.object(stage.subprocess, "Popen", side_effect=[Process(CONFLICT, 1), Process("published\n", 0)]) as popen, \
                 patch.object(stage.time, "sleep") as sleep:
                stage.publish_npm(NAME, VERSION, tarball, Path(temp))
            self.assertEqual(popen.call_count, 2)
            self.assertEqual(sleep.call_count, 1)
            self.assertIn("--provenance", popen.call_args.args[0])

    def test_npm_indexed_during_backoff_is_not_republished(self):
        with tempfile.TemporaryDirectory() as temp:
            tarball = Path(temp) / "core.tgz"
            tarball.write_bytes(b"x")
            with patch.object(stage, "npm_published", side_effect=[None, None, False]), \
                 patch.object(stage.subprocess, "Popen", return_value=Process(CONFLICT, 1)) as popen, \
                 patch.object(stage.time, "sleep"):
                self.assertFalse(stage.publish_npm(NAME, VERSION, tarball, Path(temp)))
            self.assertEqual(popen.call_count, 1)

    def test_npm_conflict_with_verified_published_package_does_not_retry(self):
        with tempfile.TemporaryDirectory() as temp:
            tarball = Path(temp) / "core.tgz"
            tarball.write_bytes(b"x")
            with patch.object(stage, "npm_published", side_effect=[None, True]), \
                 patch.object(stage.subprocess, "Popen", return_value=Process(CONFLICT, 1)) as popen:
                stage.publish_npm(NAME, VERSION, tarball, Path(temp))
            self.assertEqual(popen.call_count, 1)

    def test_npm_existing_metadata_waits_for_provenance_without_republish(self):
        with tempfile.TemporaryDirectory() as temp:
            tarball = Path(temp) / "core.tgz"
            tarball.write_bytes(b"x")
            with patch.object(stage, "npm_published", return_value=False), \
                 patch.object(stage.subprocess, "Popen") as popen:
                self.assertFalse(stage.publish_npm(NAME, VERSION, tarball, Path(temp)))
            popen.assert_not_called()

    def test_npm_permanent_error_is_not_retried(self):
        with tempfile.TemporaryDirectory() as temp:
            tarball = Path(temp) / "core.tgz"
            tarball.write_bytes(b"x")
            with patch.object(stage, "npm_published", return_value=None), \
                 patch.object(stage.subprocess, "Popen", return_value=Process("npm error E403\n", 1)) as popen:
                with self.assertRaises(subprocess.CalledProcessError) as failure:
                    stage.publish_npm(NAME, VERSION, tarball, Path(temp))
            self.assertIn("E403", failure.exception.output)
            self.assertEqual(popen.call_count, 1)

    def test_unrelated_npm_409_is_not_retried(self):
        with tempfile.TemporaryDirectory() as temp:
            tarball = Path(temp) / "core.tgz"
            tarball.write_bytes(b"x")
            with patch.object(stage, "npm_published", return_value=None), \
                 patch.object(stage.subprocess, "Popen", return_value=Process("npm error E409 version exists\n", 1)) as popen:
                with self.assertRaises(subprocess.CalledProcessError):
                    stage.publish_npm(NAME, VERSION, tarball, Path(temp))
            self.assertEqual(popen.call_count, 1)

    def test_npm_conflict_retries_are_bounded(self):
        with tempfile.TemporaryDirectory() as temp:
            tarball = Path(temp) / "core.tgz"
            tarball.write_bytes(b"x")
            with patch.object(stage, "npm_published", return_value=None), \
                 patch.object(stage.subprocess, "Popen", side_effect=lambda *_args, **_kw: Process(CONFLICT, 1)) as popen, \
                 patch.object(stage.time, "sleep") as sleep:
                with self.assertRaises(subprocess.CalledProcessError):
                    stage.publish_npm(NAME, VERSION, tarball, Path(temp))
            self.assertEqual(popen.call_count, 4)
            self.assertEqual(sleep.call_count, 3)

    def test_npm_success_defers_readback_without_republish(self):
        with tempfile.TemporaryDirectory() as temp:
            tarball = Path(temp) / "core.tgz"
            tarball.write_bytes(b"x")
            with patch.object(stage, "npm_published", return_value=None) as readback, \
                 patch.object(stage.subprocess, "Popen", return_value=Process("published\n", 0)) as popen:
                self.assertFalse(stage.publish_npm(NAME, VERSION, tarball, Path(temp)))
            self.assertEqual(readback.call_count, 1)
            self.assertEqual(popen.call_count, 1)

    def test_npm_readback_converges_after_more_than_120_seconds(self):
        now = [0]
        calls = []

        def readback(name, version, tarball, diagnostic):
            calls.append((name, now[0]))
            diagnostic["state"] = "exact version metadata is not indexed"
            return now[0] >= 130

        def sleep(seconds):
            now[0] += seconds

        with patch.object(stage, "npm_published", side_effect=readback), \
             patch.object(stage.time, "monotonic", side_effect=lambda: now[0]), \
             patch.object(stage.time, "sleep", side_effect=sleep):
            stage.wait_npm_publications({NAME: Path("core.tgz")}, VERSION)
        self.assertGreaterEqual(now[0], 130)
        self.assertEqual(calls[-1][0], NAME)

    def test_npm_readback_reports_each_pending_state_on_exhaustion(self):
        now = [0]

        def readback(name, version, tarball, diagnostic):
            diagnostic["state"] = ("exact version metadata is not indexed" if name == NAME else
                                   "exact version and tarball ready; attestation is not indexed")
            return None if name == NAME else False

        with patch.object(stage, "npm_published", side_effect=readback), \
             patch.object(stage.time, "monotonic", side_effect=lambda: now[0]), \
             patch.object(stage.time, "sleep", side_effect=lambda seconds: now.__setitem__(0, now[0] + seconds)):
            with self.assertRaisesRegex(TimeoutError, "metadata is not indexed.*attestation is not indexed"):
                stage.wait_npm_publications({NAME: Path("core.tgz"), "@allbluex/node": Path("node.tgz")},
                                            VERSION, seconds=30)

    def test_npm_pack_continues_ordered_packages_before_shared_readback(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "out").mkdir()
            (root / "LICENSE").write_text("MIT")
            for pkg in ("core", "node"):
                source = root / "ts/packages" / pkg
                (source / "build").mkdir(parents=True)
                (source / "package.json").write_text(json.dumps({"name": f"@allbluex/{pkg}", "version": VERSION}))
                (source / "README.md").write_text(pkg)

            def packed(args, **kwargs):
                if args == ["npm", "--version"]:
                    return "11.19.1"
                name = kwargs["cwd"].joinpath("package.json")
                pkg = json.loads(name.read_text())["name"].split("/")[-1]
                filename = f"allbluex-{pkg}-{VERSION}.tgz"
                Path(args[-1], filename).write_bytes(pkg.encode())
                return json.dumps([{"filename": filename}]).encode()

            now = [0]
            published = []

            def readback(name, version, tarball, diagnostic=None):
                if diagnostic is None:
                    return None
                self.assertEqual(published, [NAME, "@allbluex/node"])
                diagnostic["state"] = "exact version metadata is not indexed"
                return name != NAME or now[0] >= 130

            def accepted(args, **kwargs):
                published.append(json.loads(kwargs["cwd"].joinpath("package.json").read_text())["name"])
                return Process("+ " + published[-1], 0)

            original = Path.cwd()
            try:
                os.chdir(root)
                with patch.object(stage, "NPM", {"core": NAME, "node": "@allbluex/node"}), \
                     patch.object(stage, "ADDONS", {}), \
                     patch.object(stage.subprocess, "check_output", side_effect=packed), \
                     patch.object(stage.subprocess, "Popen", side_effect=accepted) as publish, \
                     patch.object(stage, "npm_published", side_effect=readback), \
                     patch.object(stage.time, "monotonic", side_effect=lambda: now[0]), \
                     patch.object(stage.time, "sleep", side_effect=lambda seconds: now.__setitem__(0, now[0] + seconds)):
                    stage.pack_npm(VERSION, False, root / "out")
            finally:
                os.chdir(original)
            self.assertEqual(published, [NAME, "@allbluex/node"])
            self.assertEqual(publish.call_count, 2)
            self.assertGreaterEqual(now[0], 130)

    def test_npm_auth_error_does_not_wait_on_indexed_version(self):
        with tempfile.TemporaryDirectory() as temp:
            tarball = Path(temp) / "core.tgz"
            tarball.write_bytes(b"x")
            with patch.object(stage, "npm_published", side_effect=[None, False]), \
                 patch.object(stage.subprocess, "Popen", return_value=Process("npm error E403\n", 1)):
                with self.assertRaises(subprocess.CalledProcessError):
                    stage.publish_npm(NAME, VERSION, tarball, Path(temp))


if __name__ == "__main__":
    unittest.main()
