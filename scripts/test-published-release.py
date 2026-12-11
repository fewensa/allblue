#!/usr/bin/env python3
"""Regression tests for staged release validation and publishing helpers."""
import contextlib
from datetime import datetime, timezone
import gzip
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import tarfile
import unittest
from unittest.mock import MagicMock, call, patch
import zipfile

SCRIPTS = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS / "release"))


def load(name):
    spec = importlib.util.spec_from_file_location(name, SCRIPTS / (name + ".py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


import catalog
import inspect_packages as inspect
import jitpack_install
import publish_maven
import publish_maven_repo as public
import registries
import stage
import swift_dist
import live
verify = load("verify-published-release")
fixtures = load("test-resolver-faults")
packaging = load("test-release-packaging")
V = "0.4.0"


class NativeAndDartArchives(unittest.TestCase):
    def test_windows_dll_and_import_library_use_the_shipped_names(self):
        for stem in ("allblue", "allblue_hid"):
            names = (f"bin/{stem}.dll", f"lib/{stem}.dll.lib")
            for stale in (*names, None):
                with self.subTest(stem=stem, stale=stale), zipfile.ZipFile(io.BytesIO(), "w") as archive:
                    for name in names:
                        archive.writestr(name, b"allblue_ffi.dll" if name == stale else stem.encode() + b".dll")
                    if stale:
                        with self.assertRaisesRegex(ValueError, "references"):
                            inspect.windows_linkage(archive, stem)
                    else:
                        inspect.windows_linkage(archive, stem)

    def test_dart_archive_requires_packaged_plugin_and_framework_paths(self):
        self.assertIn("pub.dev allblue_flutter", dict(verify.published(Path(self.enterContext(
            tempfile.TemporaryDirectory())), V)))
        for contents, error in [
            ({"android/build.gradle": b"srcDir '../../../../platforms/android'"}, "Out-of-archive"),
            ({"darwin/plugin.podspec": b"'Frameworks/ALLBlue.xcframework'"}, "Missing Frameworks"),
            ({"darwin/plugin.podspec": b"'Frameworks/ALLBlue.xcframework'",
              "darwin/Frameworks/ALLBlue.xcframework/Info.plist": b"plist"}, None),
        ]:
            with tarfile.open(fileobj=io.BytesIO(), mode="w:") as writer:
                for name, data in {"pubspec.yaml": b"name: allblue_core", **contents}.items():
                    item = tarfile.TarInfo(name)
                    item.size = len(data)
                    writer.addfile(item, io.BytesIO(data))
                stream = writer.fileobj
            stream.seek(0)
            with tarfile.open(fileobj=stream) as archive:
                if error:
                    with self.assertRaisesRegex(ValueError, error):
                        inspect.dart_archive(archive, "allblue_core")
                else:
                    inspect.dart_archive(archive, "allblue_core")
                with self.assertRaisesRegex(ValueError, "Missing allblue_flutter bridge"):
                    inspect.dart_archive(archive, "allblue_flutter")

    def test_flutter_dry_run_uses_local_core_and_keeps_hosted_constraint(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(contextlib.chdir(root))
        plugin = root / "allblue_flutter"
        plugin.mkdir()
        core = root / "allblue_core"
        core.mkdir()
        core_spec = core / "pubspec.yaml"
        core_spec.write_text(f"name: allblue_core\nversion: {V}\n")
        spec = f"name: allblue_flutter\nversion: {V}\ndependencies:\n  allblue_core: ^{V}\n"
        (plugin / "pubspec.yaml").write_text(spec)
        overrides = plugin / "pubspec_overrides.yaml"
        bridge = "android/src/main/java/io/allblue/"
        entries = ["pubspec.yaml", overrides.name]
        for source in ("flutter/ALLBlueFlutterPlugin", "android/ALLBlueAndroidHost",
                       "android/ALLBlueClassicBridge", "android/BleGattOperations"):
            member = bridge + source + ".java"
            (plugin / member).parent.mkdir(parents=True, exist_ok=True)
            (plugin / member).write_text("class Bridge {}")
            entries.append(member)
        ohos_files = {
            "ohos/oh-package.json5": f'{{"name":"allblue_flutter","version":"{V}"}}\n',
            "ohos/hvigorfile.ts": "export default {};\n",
            "ohos/native_hashes.ts": "export const nativeHashes = {\n} as const;\n",
            "ohos/native_libraries.ts": "export function stageNativeLibraries() {}\n",
            "ohos/index.ets": "export { default } from './src/main/ets/AllblueFlutterPlugin';\n",
            "ohos/src/main/ets/AllblueFlutterPlugin.ets": "export default class AllblueFlutterPlugin {}\n",
            "ohos/src/main/ets/AllblueOhosHost.ets": "export class AllblueOhosHost {}\n",
            "ohos/src/main/cpp/types/liballblue_ohos_napi/oh-package.json5": f'{{"name":"liballblue_ohos_napi.so","version":"{V}"}}\n',
            "ohos/src/main/cpp/types/liballblue_ohos_napi/index.d.ts": "export const registerHost: () => void;\n",
        }
        for member, text in ohos_files.items():
            (plugin / member).parent.mkdir(parents=True, exist_ok=True)
            (plugin / member).write_text(text)
            entries.append(member)
        archive_list = ("MSG : Package has 0 warnings.\nCreating .tar.gz stream containing:\n"
                        + "".join(f"    | {name}\n" for name in entries))

        def dry_run(args, *, cwd, **_):
            self.assertEqual(args, ["flutter", "pub", "publish", "--dry-run", "--verbose"])
            self.assertEqual(cwd, plugin)
            self.assertEqual(overrides.read_text(), "dependency_overrides:\n  allblue_core:\n    path: ../allblue_core\n")
            self.assertEqual((plugin / "pubspec.yaml").read_text(), spec)
            return subprocess.CompletedProcess(args, 0, stdout=archive_list)

        with patch.object(registries.subprocess, "run", side_effect=dry_run) as pub:
            core_spec.write_text("name: allblue_core\nversion: 0.0.0\n")
            with self.assertRaisesRegex(ValueError, "Expected staged allblue_core"):
                registries.stage_dart_archive(plugin, "allblue_flutter", V)
            pub.assert_not_called()
            core_spec.write_text(f"name: allblue_core\nversion: {V}\n")
            registries.stage_dart_archive(plugin, "allblue_flutter", V)

        self.assertFalse(overrides.exists())
        with tarfile.open(root / "dart-readiness/allblue_flutter.tar.gz") as archive:
            self.assertNotIn(overrides.name, archive.getnames())
            self.assertEqual(archive.extractfile("pubspec.yaml").read().decode(), spec)

        with patch.object(registries.subprocess, "run", return_value=subprocess.CompletedProcess(
                ["flutter"], 1, stdout="ERR : synthetic failure")):
            with self.assertRaisesRegex(RuntimeError, "synthetic failure"):
                registries.stage_dart_archive(plugin, "allblue_flutter", V)
        self.assertFalse(overrides.exists())


class CratePublishing(unittest.TestCase):
    def setUp(self):
        self.output = self.enterContext(contextlib.redirect_stdout(io.StringIO()))
        self.popen = self.enterContext(patch.object(registries.subprocess, "Popen"))
        self.sleep = self.enterContext(patch.object(registries.time, "sleep"))
        self.ready = self.enterContext(patch.object(registries, "ready", return_value=False))

    def cargo(self, status, output):
        process = MagicMock(stdout=io.StringIO(output))
        process.wait.return_value = status
        return contextlib.nullcontext(process)

    def test_rate_limit_retry_after_timestamp(self):
        error = "error: status 429 Too Many Requests: Please try again after Wed, 02 Dec 2026 13:07:05 GMT.\n"
        self.popen.side_effect = [self.cargo(101, error), self.cargo(0, "Uploaded allblue\n")]
        retry_at = datetime(2026, 12, 2, 13, 7, 5, tzinfo=timezone.utc).timestamp()
        with patch.object(registries.time, "time", return_value=retry_at - 24.5):
            registries.publish_crate("allblue", V)
        self.sleep.assert_called_once_with(30)
        self.ready.assert_called_once_with("crates", "allblue", V)
        publish = call(("cargo", "publish", "-p", "allblue"), cwd="rust", stdout=subprocess.PIPE,
                       stderr=subprocess.STDOUT, text=True, errors="replace")
        self.assertEqual(self.popen.call_args_list, [publish, publish])
        self.assertIn(error, self.output.getvalue())
        self.assertIn("waiting 30s until 2026-12-02 13:07:10 UTC", self.output.getvalue())
        self.assertIn("Uploaded allblue", self.output.getvalue())

    def test_rate_limit_backoff_is_bounded(self):
        self.popen.side_effect = [self.cargo(101, "error: Too Many Requests\n") for _ in range(7)]
        with self.assertRaises(subprocess.CalledProcessError):
            registries.publish_crate("allblue", V)
        self.assertEqual(self.sleep.call_args_list, [call(delay) for delay in (60, 120, 300, 600, 600, 600)])
        self.assertEqual(self.popen.call_count, 7)

    def test_rate_limit_rechecks_registry_before_retry(self):
        self.popen.return_value = self.cargo(101, "error: status 429\n")
        self.ready.return_value = True
        registries.publish_crate("allblue", V)
        self.sleep.assert_called_once_with(60)
        self.ready.assert_called_once_with("crates", "allblue", V)
        self.popen.assert_called_once()

    def test_already_uploaded_is_success_if_version_is_ready(self):
        error = f"error: crate version `{V}` is already uploaded\n"
        self.popen.return_value = self.cargo(101, error)
        self.ready.return_value = True
        registries.publish_crate("allblue", V)
        self.ready.assert_called_once_with("crates", "allblue", V)
        self.popen.assert_called_once()
        self.sleep.assert_not_called()

    def test_non_rate_limit_error_fails_without_retry(self):
        error = "error: status 403 Forbidden\n"
        self.popen.return_value = self.cargo(101, error)
        with self.assertRaises(subprocess.CalledProcessError) as failed:
            registries.publish_crate("allblue", V)
        self.assertEqual(failed.exception.output, error)
        self.assertIn(error, self.output.getvalue())
        self.popen.assert_called_once()
        self.sleep.assert_not_called()
        self.ready.assert_not_called()


class Packages(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.dist = self.root / "release-dist"

    def test_miniapp_release(self):
        names = list(catalog.NPM.values())
        self.assertLess(names.index("@allbluex/core"), names.index("@allbluex/miniapp"))
        self.assertLess(names.index("@allbluex/miniapp"), names.index("allbluex"))
        for pkg in ("miniapp", "allblue"):
            source = SCRIPTS.parent / "ts/packages" / pkg / "package.json"
            doc = json.loads(stage.rewrite_manifest(source, V))
            inspect.npm_dependencies(doc["name"], doc["dependencies"], V)
            with self.assertRaises(ValueError):
                inspect.npm_dependencies(doc["name"], {}, V)
        checks = dict(verify.published(self.root, V))
        for name in ("npm @allbluex/miniapp", "npm @allbluex/net", "crates.io allblue-net", "pub.dev allblue_net"):
            self.assertIn(name, checks)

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

    def test_split_manifest_and_pins(self):
        manifest = fixtures.manifests(self.dist, split=True)
        doc = inspect.release_dist(self.dist, V, require_splits=True)
        self.assertEqual(len(swift_dist.pins(doc, V)), 9)
        self.assertIn("allblue-wireless-v0.4.0-android-arm64.aar", catalog.dart_pins(doc, "allblue"))
        self.assertNotIn("allblue-wireless-v0.4.0-android-arm64.aar", catalog.dart_pins(doc, "allblue-hid"))
        self.assertEqual(len(inspect.assets(V, split=True)), 37)
        self.assertTrue(manifest.is_file())

    def test_ohos_manifest_pins_and_har_parity(self):
        self.assertFalse(catalog.has_published_ohos("0.2.11"))
        self.assertTrue(catalog.has_published_ohos("0.3.0"))
        self.assertEqual(len(inspect.assets("0.3.0", split=True, ohos=True)), 40)
        manifest = fixtures.manifests(self.dist, split=True, ohos=True)
        doc = inspect.release_dist(self.dist, V, require_splits=True, require_ohos=True)
        inspect.ohos_payloads(self.dist, V)
        pins = catalog.ohos_pins(doc)
        self.assertEqual(sorted(pins), [
            f"allblue-v{V}-ohos-arm64-v8a.tar.gz",
            f"allblue-v{V}-ohos-x86_64.tar.gz",
        ])
        for asset in (*pins, f"allblue-v{V}-ohos-arkts.har"):
            self.assertNotIn(asset, catalog.dart_pins(doc, "allblue"))
        repo = self.root / "ohos-repo"
        (repo / "dart/packages/allblue_flutter/ohos").mkdir(parents=True)
        fixtures.cli("sync-sdk-hashes.py", "--manifest", manifest, "--repo-root", repo)
        fixtures.cli("sync-sdk-hashes.py", "--manifest", manifest, "--repo-root", repo, "--check")
        hashes_ts = (repo / "dart/packages/allblue_flutter/ohos/native_hashes.ts").read_text()
        for asset, digest in pins.items():
            self.assertIn(f'    "{asset}": "{digest}",', hashes_ts)
        har = self.dist / f"allblue-v{V}-ohos-arkts.har"
        with tarfile.open(har, "r:gz") as source:
            entries = [(m.name, source.extractfile(m).read()) for m in source.getmembers() if m.isfile()]
        with tarfile.open(har, "w:gz") as writer:
            for name, data in entries:
                if name == "package/libs/x86_64/liballblue_hid.so":
                    data = data + b"tampered"
                info = tarfile.TarInfo(name)
                info.size = len(data)
                writer.addfile(info, io.BytesIO(data))
        with self.assertRaisesRegex(ValueError, "differs from archive"):
            inspect.ohos_payloads(self.dist, V)

    def test_pre_ohos_flutter_archive_readback(self):
        java = "android/src/main/java/io/allblue/"
        android_only = {
            "pubspec.yaml": b"name: allblue_flutter\n",
            **{f"{java}{src}.java": b"class Bridge {}" for src in (
                "flutter/ALLBlueFlutterPlugin", "android/ALLBlueAndroidHost",
                "android/ALLBlueClassicBridge", "android/BleGattOperations",
            )},
        }
        buf = io.BytesIO()
        with tarfile.open(fileobj=buf, mode="w:gz") as writer:
            for name, data in android_only.items():
                info = tarfile.TarInfo(name)
                info.size = len(data)
                writer.addfile(info, io.BytesIO(data))
        raw = buf.getvalue()
        digest = hashlib.sha256(raw).hexdigest()
        with tarfile.open(fileobj=io.BytesIO(raw)) as archive:
            inspect.dart_archive(archive, "allblue_flutter", require_ohos=False)
            with self.assertRaisesRegex(ValueError, "Missing allblue_flutter OHOS file"):
                inspect.dart_archive(archive, "allblue_flutter")
        for version, expected_error in (("0.2.11", None), ("0.3.0", "Missing allblue_flutter OHOS file")):
            row = {"latest": {"version": version, "pubspec": {"name": "allblue_flutter"},
                              "archive_url": "https://pub.dev/mock.tar.gz", "archive_sha256": digest}}
            with patch.object(live, "document", return_value=row), \
                    patch.object(live, "fetch", return_value=raw):
                if expected_error:
                    with self.assertRaisesRegex(ValueError, expected_error):
                        live.dart("allblue_flutter", version)
                else:
                    live.dart("allblue_flutter", version)

    def test_swift_mirror(self):
        with contextlib.redirect_stdout(io.StringIO()):
            manifest = fixtures.manifests(self.dist)
        doc = json.loads(manifest.read_bytes())
        mirror, receipt = self.root / "mirror", self.root / "swift-dist-readiness"
        swift_dist.stage(mirror, receipt, doc, V)
        self.assertEqual((mirror / "Package.swift").read_bytes(), (receipt / "Package.swift").read_bytes())
        check = dict(verify.staged(self.root, V))["SwiftPM mirror"]
        check()
        for name, (_, digest) in swift_dist.pins(doc, V).items():
            header = mirror / "Sources" / ("C" + name) / "include" / "bridge.h"
            self.assertTrue((header.parent / header.read_text().split('"')[1]).is_file())
            text = (mirror / "Package.swift").read_text()
            (receipt / "Package.swift").write_text(text.replace(digest, "0"*64))
            with self.assertRaisesRegex(ValueError, "binary targets"):
                check()
        with patch.object(live, "document", return_value={"ref": "refs/tags/" + V}), \
                patch.object(live, "fetch", return_value=text.encode()) as raw:
            live.swift(V, self.dist)
            raw.assert_called_once_with(f"https://raw.githubusercontent.com/fewensa/allblue-release/{V}/Package.swift")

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

    def test_gzip_nuget_registration(self):
        url = "https://api.nuget.org/v3/registration5-gz-semver2/allblue/0.4.0.json"
        response = MagicMock(status=200, headers={"Content-Encoding": "gzip"})
        response.read.return_value = gzip.compress(b'{"listed": true}')
        with patch.dict(os.environ, {"GH_TOKEN": "fixture"}), patch.object(catalog, "urlopen") as opener:
            opener.return_value.__enter__.return_value = response
            self.assertEqual(live.document(url), {"listed": True})
            request = opener.call_args.args[0]
            self.assertFalse(request.has_header("Authorization"))
            self.assertEqual(request.get_header("User-agent"), "allblue-release-verifier/1.0")

    def test_github_token_scoped_to_api(self):
        with patch.dict(os.environ, {"GH_TOKEN": "fixture"}), patch.object(catalog, "urlopen") as opener:
            opener.return_value.__enter__.return_value = MagicMock(status=200, headers={})
            catalog.fetch("https://api.github.com/repos/fewensa/allblue")
            request = opener.call_args.args[0]
            self.assertEqual(request.get_header("Authorization"), "Bearer fixture")
            self.assertNotIn("Authorization", request.headers)
            self.assertEqual(request.get_header("Accept"), "application/vnd.github+json")

    def test_maven_auth_is_not_forwarded_on_redirect(self):
        url = f"{catalog.GITHUB_PACKAGES_MAVEN_URL}/io/allblue/allblue-api/maven-metadata.xml"
        with patch.dict(os.environ, {"GITHUB_TOKEN": "fixture"}, clear=True), patch.object(catalog, "urlopen") as opener:
            opener.return_value.__enter__.return_value = MagicMock(status=200, headers={})
            catalog.fetch(url)
            request = opener.call_args.args[0]
            self.assertEqual(request.get_header("Authorization"), "Bearer fixture")
            self.assertNotIn("Authorization", request.headers)
        with patch.dict(os.environ, {}, clear=True), self.assertRaisesRegex(ValueError, "read:packages"):
            catalog.fetch(url)

    def test_anonymous_maven_checks_every_pom_and_binary(self):
        version = "0.3.1"
        checks = dict(verify.published(self.root, version))
        with patch.dict(os.environ, {"GITHUB_TOKEN": "fixture", "GH_TOKEN": "fixture"}), \
                patch.object(live, "urlopen") as opener:
            response = opener.return_value.__enter__.return_value
            response.status = 200
            for artifact, ext in catalog.MAVEN.items():
                self.assertIn(f"GitHub Packages Maven {artifact}", checks)
                checks[f"Anonymous Maven {artifact}"]()
                requests = [row.args[0] for row in opener.call_args_list[-2:]]
                for request, suffix in zip(requests, ("pom", ext)):
                    self.assertEqual(request.full_url, "https://raw.githubusercontent.com/fewensa/allblue-release/"
                                     "main/maven/" + catalog.maven_path(artifact, version, suffix))
                    self.assertEqual(request.get_method(), "HEAD")
                    self.assertFalse(request.has_header("Authorization"))
            self.assertEqual(opener.call_count, 2 * len(catalog.MAVEN))
            response.status = 204
            with self.assertRaisesRegex(ValueError, "204"):
                checks["Anonymous Maven allblue-hid-android"]()

    def test_legacy_maven_window_and_artifact_parity(self):
        version_xml = b"<metadata><versioning><versions><version>0.4.0</version>%s</versions></versioning></metadata>"
        with patch.object(catalog.subprocess, "check_output", return_value="abc\trefs/heads/maven-repo\n") as refs, \
                patch.object(catalog, "fetch", return_value=version_xml % b"") as metadata:
            self.assertIsNone(catalog.legacy_maven_ref("0.5.0"))
            refs.assert_not_called()
            self.assertEqual(catalog.legacy_maven_ref("0.4.0"), "abc")
            metadata.assert_not_called()
            self.assertEqual(catalog.legacy_maven_ref("0.4.2"), "abc")
            metadata.return_value = version_xml % b"<version>0.4.2</version>"
            self.assertEqual(catalog.legacy_maven_ref("0.4.2"), "abc")
            self.assertIsNone(catalog.legacy_maven_ref("0.4.10"))
            refs.return_value = ""
            self.assertIsNone(catalog.legacy_maven_ref("0.4.10"))
        version = "0.4.0"
        with patch.object(verify, "legacy_maven_ref", return_value="abc"):
            checks = dict(verify.published(self.root, version))
        self.assertEqual(len(checks), 72)
        artifact = "allblue-hid-android"
        with patch.object(live, "fetch", return_value=b"same bytes") as fetch:
            checks[f"Anonymous Maven {artifact}"]()
            self.assertEqual([call.args[0] for call in fetch.call_args_list], [
                f"{base}/{catalog.maven_path(artifact, version, ext)}"
                for ext in ("pom", "aar")
                for base in (catalog.MAVEN_URL, catalog.LEGACY_MAVEN_URL)
            ])
        with patch.object(live, "fetch", side_effect=[b"new", b"different"]):
            with self.assertRaisesRegex(ValueError, "Maven mirrors disagree"):
                checks[f"Anonymous Maven {artifact}"]()

    def test_jitpack_install(self):
        # JSON is a YAML subset, so the build config needs no extra parser.
        config = json.loads((SCRIPTS.parent / "jitpack.yml").read_text())
        self.assertEqual(config["jdk"], ["openjdk17"])
        self.assertEqual(config["install"], ["python3 scripts/release/jitpack_install.py"])
        with contextlib.redirect_stdout(io.StringIO()):
            fixtures.manifests(self.dist)
        def download(url):
            if "/releases/tag/" in url:
                return b"release"
            return (self.dist / url.split("/")[-1]).read_bytes()
        with patch.object(jitpack_install, "fetch", side_effect=download), \
                patch.object(jitpack_install, "sync_hashes") as sync:
            for path in jitpack_install.release_aars("v" + V, self.root):
                self.assertEqual(path.read_bytes(), (self.dist / path.name).read_bytes())
            sync.assert_called_once_with(self.root / "manifest.json")
            path = self.dist / catalog.asset_name("allblue-hid", V, "android-universal")
            path.write_bytes(b"corrupt")
            with self.assertRaisesRegex(ValueError, "SHA-256 mismatch"):
                jitpack_install.release_aars(V, self.root)
            sync.assert_called_once()
            self.assertEqual(jitpack_install.release_aars("main-SNAPSHOT", self.root), [])

    def test_jitpack_coordinates(self):
        with patch.dict(os.environ, {"GROUP": "com.github.fewensa", "ARTIFACT": "allblue", "VERSION": "v" + V}), \
                patch.object(jitpack_install, "release_aars", return_value=[]), \
                patch.object(jitpack_install.subprocess, "run") as run:
            jitpack_install.install()
        args = run.call_args.args[0]
        self.assertIn("-PallblueGroup=com.github.fewensa.allblue", args)
        self.assertIn("-Pversion=v" + V, args)
        self.assertEqual(args[-1], "publishToMavenLocal")

    def test_maven_resume(self):
        from urllib.error import HTTPError
        def remote(artifact, *args):
            if artifact in ("allblue-java", "allblue-hid-android"):
                raise HTTPError("url", 404, "missing", {}, io.BytesIO())
        with patch.object(live, "maven", side_effect=remote), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(publish_maven.missing_tasks(V, self.dist, self.root), [
                ":allblue-java:publishSdkPublicationToGitHubPackagesRepository",
                ":publishHidAndroidPublicationToGitHubPackagesRepository",
            ])
        denied = self.enterContext(HTTPError("url", 403, "denied", {}, io.BytesIO()))
        with patch.object(live, "maven", side_effect=denied):
            with self.assertRaises(HTTPError):
                publish_maven.missing_tasks(V, self.dist, self.root)

    def test_staged_maven_payload_checks(self):
        with contextlib.redirect_stdout(io.StringIO()):
            fixtures.manifests(self.dist)
        aar = self.dist / catalog.asset_name("allblue", V, "android-universal")
        classes = io.BytesIO()
        with zipfile.ZipFile(classes, "w") as jar:
            for name in inspect.ANDROID_CLASSES:
                jar.writestr("io/allblue/" + name + ".class", b"fixture")
        with zipfile.ZipFile(aar, "a") as archive:
            archive.writestr("classes.jar", classes.getvalue())
            for name in catalog.layout("allblue", "android-universal")[1]:
                archive.writestr(name.replace("liballblue.so", "liballblue_jni.so"), b"fixture")
        repo = self.root / "maven-dryrun-dist"
        pins = "".join(f"{name}={digest}\n" for pkg in catalog.PACKAGES
                       for name, digest in inspect.package_hashes(self.dist, pkg).items())
        for artifact in catalog.LEGACY_MAVEN:
            ext = catalog.MAVEN[artifact]
            path = repo / catalog.maven_path(artifact, V, ext)
            path.parent.mkdir(parents=True)
            pom = path.with_suffix(".pom")
            dependency = (f"<dependencies><dependency><groupId>io.allblue</groupId><artifactId>allblue-hid</artifactId>"
                          f"<version>{V}</version><scope>compile</scope></dependency></dependencies>"
                          if artifact == "allblue-hid-android" else "")
            pom.write_text(f"""<project xmlns="http://maven.apache.org/POM/4.0.0">
              <groupId>io.allblue</groupId><artifactId>{artifact}</artifactId><version>{V}</version>
              <packaging>{ext}</packaging><name>{artifact}</name><description>Fixture</description>
              <url>https://github.com/fewensa/allblue</url><scm><connection>git</connection></scm>
              <licenses><license><name>MIT License</name></license></licenses>
              <developers><developer><id>fewensa</id></developer></developers>{dependency}</project>""")
            if ext == "aar":
                name = catalog.asset_name(artifact.removesuffix("-android"), V, "android-universal")
                path.write_bytes((self.dist / name).read_bytes())
            else:
                with zipfile.ZipFile(path, "w") as archive:
                    archive.writestr("Fixture.class", b"fixture")
                    if artifact == "allblue-hid":
                        archive.writestr("io/allblue/hid/ALLBlueHidDevice.class", b"fixture")
                    if artifact == "allblue-jni":
                        archive.writestr("io/allblue/native-hashes.properties", pins)
                        for name, platform in inspect.JNI_TARGETS.items():
                            archive.writestr("io/allblue/jni/" + name, packaging.native_header(platform))
            for file in (path, pom):
                public.write_checksums(file)
            public.merge_metadata(path.parent.parent, V)
        check = dict(verify.staged(self.root, V))["Public Maven repository"]
        check()
        aar = repo / catalog.maven_path("allblue-hid-android", V, "aar")
        pom = aar.with_suffix(".pom")
        original = pom.read_text()
        for invalid in ("runtime", "provided"):
            pom.write_text(original.replace("<scope>compile", "<scope>" + invalid))
            with self.assertRaisesRegex(ValueError, "Expected compile dependency"):
                check()
        pom.write_text(original)
        checksum = Path(f"{pom}.md5")
        checksum.write_text("invalid")
        with self.assertRaisesRegex(ValueError, "Wrong Maven checksum"):
            check()
        public.write_checksums(pom)
        with zipfile.ZipFile(aar, "a") as archive:
            archive.writestr("unexpected", b"changed")
        with self.assertRaisesRegex(ValueError, "Wrong release AAR"):
            check()
        jni = repo / catalog.maven_path("allblue-jni", V, "jar")
        with zipfile.ZipFile(jni, "w") as archive:
            archive.writestr("Fixture.class", b"fixture")
            archive.writestr("io/allblue/native-hashes.properties", "")
        with self.assertRaisesRegex(ValueError, "native hashes"):
            check()

    def test_optional_github_asset_digest(self):
        with patch.object(live, "fetch", return_value=b"asset"):
            path = live.checked_file(self.root, "manifest.json", "unused")
            self.assertEqual(path.read_bytes(), b"asset")
            with self.assertRaisesRegex(ValueError, "SHA-256 mismatch"):
                live.checked_file(self.root, "manifest.json", "unused", "0" * 64)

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
