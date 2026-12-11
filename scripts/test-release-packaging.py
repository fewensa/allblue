#!/usr/bin/env python3
"""Regression checks for net package ordering and native JNI resource staging."""
import io
import json
from pathlib import Path
import subprocess
import struct
import sys
import tarfile
import tempfile
import tomllib
import unittest
from unittest.mock import patch
from xml.etree import ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts/release"))
import catalog
import inspect_packages as inspect
import registries
import stage
import publish_maven_repo as public


def native_header(platform):
    data = bytearray(128)
    arm = platform.endswith("arm64")
    if platform.startswith("linux"):
        data[:6] = b"\x7fELF\x02\x01"
        struct.pack_into("<HH", data, 16, 3, 183 if arm else 62)
    elif platform.startswith("darwin"):
        struct.pack_into("<II", data, 0, 0xfeedfacf, 0x100000c if arm else 0x1000007)
    else:
        data[:2] = b"MZ"
        struct.pack_into("<I", data, 60, 64)
        data[64:68] = b"PE\0\0"
        struct.pack_into("<H", data, 68, 0xaa64 if arm else 0x8664)
    return data


class Packaging(unittest.TestCase):
    def test_dart_publish_warning_count(self):
        for summary in ("MSG : Package has 0 warnings.", "    | Package has 0 warnings and 1 hint."):
            with self.subTest(summary=summary):
                registries.require_no_dart_warnings("allblue_net", summary)
        for summary in ("    | Package has 1 warning.", "    | Package has 2 warnings and 1 hint."):
            with self.subTest(summary=summary), self.assertRaisesRegex(ValueError, "reported warnings"):
                registries.require_no_dart_warnings("allblue_net", summary)
        with self.assertRaisesRegex(ValueError, "did not report a unique warning count"):
            registries.require_no_dart_warnings("allblue_net", "MSG : The server may enforce additional checks.")

    def test_release_order(self):
        for waves, net, earlier, later in (
            (catalog.CRATES, "allblue-net", ["allblue-core", "allblue-pal"], ["allblue", "allblue-ffi"]),
            (catalog.DART, "allblue_net", ["allblue_core"], ["allblue"]),
            ([(name,) for name in catalog.NPM.values()], "@allbluex/net", ["@allbluex/core", "@allbluex/node"], ["allbluex"]),
        ):
            ranks = {name: index for index, wave in enumerate(waves) for name in wave}
            self.assertTrue(all(ranks[name] < ranks[net] for name in earlier))
            self.assertTrue(all(ranks[net] < ranks[name] for name in later))

    def test_internal_crate_pins_and_publication_waves(self):
        ranks = {name: index for index, wave in enumerate(catalog.CRATES) for name in wave}
        version = tomllib.loads((ROOT / "rust/Cargo.toml").read_text())["workspace"]["package"]["version"]
        for crate, rank in ranks.items():
            manifest = tomllib.loads((ROOT / "rust/crates" / crate / "Cargo.toml").read_text())
            for table in (manifest, *manifest.get("target", {}).values()):
                for alias, spec in table.get("dependencies", {}).items():
                    if isinstance(spec, dict) and "path" in spec:
                        dependency = spec.get("package", alias)
                        with self.subTest(crate=crate, dependency=dependency):
                            self.assertEqual(spec["version"], version)
                            self.assertLess(ranks[dependency], rank)

    def test_jni_platforms(self):
        files = {"io/allblue/jni/" + path: native_header(platform) for path, platform in inspect.JNI_TARGETS.items()}
        inspect.desktop_jni(files)
        for key in files:
            without = dict(files)
            del without[key]
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "Missing desktop JNI"):
                inspect.desktop_jni(without)
        key = next(name for name in files if "/macos-x86_64/" in name)
        files[key] = native_header("darwin-arm64")
        with self.assertRaisesRegex(ValueError, "architecture"):
            inspect.desktop_jni(files)

    def test_legacy_maven_window_uses_published_versions(self):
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

    def test_public_maven_accumulates_releases_and_preserves_swift(self):
        for fmt in ("sha1", "sha256"):
            with self.subTest(fmt=fmt), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                seed, remote = root / "seed", root / "origin"
                branch, prefix = ("main", Path("maven")) if fmt == "sha1" else ("maven-repo", Path("."))
                subprocess.run(["git", "init", "-b", branch, "--object-format=" + fmt, seed], check=True)
                git = ["git", "-C", seed]
                (seed / "Package.swift").write_text("Swift fixture")
                subprocess.run([*git, "add", "Package.swift"], check=True)
                subprocess.run([*git, "-c", "user.name=Publisher", "-c", "user.email=publisher@example.org",
                                "commit", "-m", "Source"], check=True)
                subprocess.run(["git", "clone", "--bare", seed, remote], check=True)
                git = ["git", "-C", remote]
                ref = f"refs/heads/{branch}"
                for index, version in enumerate(("0.2.1", "0.3.0", "0.2.2", "0.2.2")):
                    local = root / "artifacts"
                    repo = root / str(index)
                    public.checkout(repo, remote.as_uri(), branch)
                    for artifact, ext in catalog.MAVEN.items():
                        path = local / catalog.maven_path(artifact, version, ext)
                        path.parent.mkdir(parents=True, exist_ok=True)
                        path.write_text(version if index < 3 else "Different retry payload")
                        path.with_suffix(".pom").write_text(artifact)
                        public.write_checksums(path)
                    public.stage(local, repo / prefix, version, dry_run=(index == 0))
                    public.push(repo, version, remote.as_uri(), branch, prefix)
                self.assertEqual(subprocess.check_output([*git, "rev-list", "--count", ref], text=True).strip(), "4")
                self.assertEqual((repo / "Package.swift").read_text(), "Swift fixture")
                self.assertFalse(any((repo / prefix).rglob("*.sha256.sha256")))
                for artifact, ext in catalog.MAVEN.items():
                    metadata = repo / prefix / "io/allblue" / artifact / "maven-metadata.xml"
                    doc = ET.parse(metadata)
                    self.assertEqual(doc.findtext("versioning/release"), "0.3.0")
                    self.assertEqual(doc.findtext("versioning/latest"), "0.3.0")
                    versions = [n.text for n in doc.findall("versioning/versions/version")]
                    self.assertEqual(versions, ["0.2.1", "0.2.2", "0.3.0"])
                    for version in versions:
                        path = repo / prefix / catalog.maven_path(artifact, version, ext)
                        self.assertEqual(path.read_text(), version)
                        for file in (path, path.with_suffix(".pom"), metadata):
                            self.assertEqual({side.suffix for side, _ in public.checksums(file)},
                                             {".md5", ".sha1", ".sha256"})
                            for side, expected in public.checksums(file):
                                self.assertEqual(side.read_text().strip(), expected)

    def test_net_npm_tarball(self):
        pkg = ROOT / "ts/packages/net/package.json"
        version = json.loads(pkg.read_text())["version"]
        manifest = stage.rewrite_manifest(pkg, version).encode()
        entries = {"package/package.json": manifest, "package/README.md": b"Net"}
        entries.update({"package/build/index." + ext: b"content" for ext in ("js", "mjs", "d.ts", "d.mts")})
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "net.tgz"
            for missing in (None, "package/build/index.mjs"):
                with tarfile.open(path, "w:gz") as archive:
                    for name, data in entries.items():
                        if name != missing:
                            member = tarfile.TarInfo(name)
                            member.size = len(data)
                            archive.addfile(member, io.BytesIO(data))
                if missing:
                    with self.assertRaisesRegex(ValueError, "Missing @allbluex/net"):
                        inspect.npm_tarball(path, "@allbluex/net", version, None)
                else:
                    inspect.npm_tarball(path, "@allbluex/net", version, None)


if __name__ == "__main__":
    unittest.main()
