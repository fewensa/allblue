#!/usr/bin/env python3
"""Regression checks for net package ordering and native JNI resource staging."""
import io
import json
from pathlib import Path
import struct
import sys
import tarfile
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts/release"))
import catalog
import inspect_packages as inspect
import stage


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
    def test_release_order(self):
        for waves, net, earlier, later in (
            (catalog.CRATES, "allblue-net", ["allblue-core", "allblue-pal"], ["allblue", "allblue-ffi"]),
            (catalog.DART, "allblue_net", ["allblue_core"], ["allblue"]),
            ([(name,) for name in catalog.NPM.values()], "@allbluex/net", ["@allbluex/core", "@allbluex/node"], ["allbluex"]),
        ):
            ranks = {name: index for index, wave in enumerate(waves) for name in wave}
            self.assertTrue(all(ranks[name] < ranks[net] for name in earlier))
            self.assertTrue(all(ranks[net] < ranks[name] for name in later))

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
