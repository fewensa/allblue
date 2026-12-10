from pathlib import Path
from zipfile import ZipFile

from hatchling.build import build_wheel
import pytest


@pytest.mark.parametrize("package", ["allblue", "allblue-hid"])
@pytest.mark.parametrize("platform, library", [
    ("manylinux2014_x86_64", "lib{}.so"),
    ("manylinux2014_aarch64", "lib{}.so"),
    ("manylinux2014_armv7l", "lib{}.so"),
    ("macosx_11_0_universal2", "lib{}.dylib"),
    ("win_amd64", "{}.dll"),
    ("win_arm64", "{}.dll"),
    ("win32", "{}.dll"),
])
def test_release_wheel(package, platform, library, monkeypatch, tmp_path):
    module = package.replace("-", "_")
    filename = library.format(module)
    payload = (platform + filename).encode()
    (tmp_path / filename).write_bytes(payload)
    monkeypatch.setenv("ALLBLUE_WHEEL_TAG", platform)
    monkeypatch.setenv("ALLBLUE_LIB_DIR", str(tmp_path))
    monkeypatch.setenv("ALLBLUE_LIB_FILENAME", filename)
    monkeypatch.setenv("ALLBLUE_BUILD_FROM_SOURCE", "1")
    monkeypatch.setenv("ALLBLUE_OFFLINE", "1")
    monkeypatch.chdir(Path(__file__).resolve().parents[2] / package)

    name = build_wheel(str(tmp_path))
    tag = f"py3-none-{platform}"
    assert name == f"{module}-0.2.11-{tag}.whl"
    with ZipFile(tmp_path / name) as wheel:
        assert wheel.read(f"{module}/_libs/{filename}") == payload
        metadata = wheel.read(f"{module}-0.2.11.dist-info/WHEEL").decode().splitlines()
        assert "Root-Is-Purelib: false" in metadata
        assert f"Tag: {tag}" in metadata
