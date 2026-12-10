"""Verify the HAR builder fails before publishing malformed native inputs or output."""
import io
from pathlib import Path
import runpy
import struct
import tarfile
import tempfile
import unittest

BUILD = runpy.run_path(str(Path(__file__).resolve().parents[1] / "build-har.py"))
ABIS = BUILD["ABIS"]
LIBRARIES = BUILD["LIBRARIES"]
native_inputs = BUILD["native_inputs"]
verify_archive = BUILD["verify_archive"]


class HarPackagingTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        for abi, machine in ABIS.items():
            arch = self.root / abi
            arch.mkdir()
            for library in LIBRARIES:
                header = bytearray(64)
                header[:7] = b"\x7fELF\x02\x01\x01"
                struct.pack_into("<HH", header, 16, 3, machine)
                (arch / library).write_bytes(header + library.encode())

    def archive(self, files):
        result = self.root / "allblue.har"
        with tarfile.open(result, "w:gz") as archive:
            for name, contents in files.items():
                member = tarfile.TarInfo(f"package/{name}")
                member.size = len(contents)
                archive.addfile(member, io.BytesIO(contents))
        return result

    def test_exact_native_content(self):
        inputs = native_inputs(self.root)
        files = {name: path.read_bytes() for name, path in inputs.items()}
        for name in ("oh-package.json5", "index.d.ts", "types/Public.d.ts",
                     f"{BUILD['NAPI_PATH']}/oh-package.json5", f"{BUILD['NAPI_PATH']}/index.d.ts"):
            files[name] = b"fixture"
        verify_archive(self.archive(files), inputs)
        key = "libs/x86_64/liballblue_hid.so"
        files[key] += b"modified"
        with self.assertRaisesRegex(ValueError, "differs from its release input"):
            verify_archive(self.archive(files), inputs)
        del files[key]
        with self.assertRaisesRegex(ValueError, "expected one regular file"):
            verify_archive(self.archive(files), inputs)

    def test_wrong_abi_is_rejected(self):
        name = "liballblue_ohos_napi.so"
        (self.root / "x86_64" / name).write_bytes((self.root / "arm64-v8a" / name).read_bytes())
        with self.assertRaisesRegex(ValueError, "x86_64 ELF shared library"):
            native_inputs(self.root)


if __name__ == "__main__":
    unittest.main()
