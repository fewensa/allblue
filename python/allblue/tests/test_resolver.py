import hashlib
import importlib
import io
import json
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import subprocess
import sys
import tarfile
import threading
import zipfile

import pytest


@pytest.fixture(params=["allblue", "allblue_hid"])
def resolver(request, monkeypatch, tmp_path):
    module = importlib.import_module(request.param + "._loader")
    pins = importlib.import_module(request.param + "._native_hashes").NATIVE_HASHES
    for name in ("ALLBLUE_LIB_DIR", "ALLBLUE_BUILD_FROM_SOURCE", "ALLBLUE_OFFLINE"):
        monkeypatch.delenv(name, raising=False)
    monkeypatch.setenv("ALLBLUE_CACHE_DIR", str(tmp_path / "cache"))
    mirror = tmp_path / "mirror"
    release = mirror / ("v" + module.VERSION)
    release.mkdir(parents=True)
    monkeypatch.setenv("ALLBLUE_MIRROR_URL", mirror.as_uri())
    extension = ".zip" if sys.platform == "win32" else ".tar.gz"
    asset = release / f"{module.PACKAGE}-v{module.VERSION}-{module._reference().host_target()}{extension}"
    data = b"library payload"
    member = module._member().as_posix()
    target = module._reference().host_target()
    _, required = module._reference().layout(module.PACKAGE, target)
    if extension == ".zip":
        with zipfile.ZipFile(asset, "w") as archive:
            for name in required:
                archive.writestr(name, data if name == member else b"")
    else:
        with tarfile.open(asset, "w:gz") as archive:
            for name in required:
                content = data if name == member else b""
                entry = tarfile.TarInfo(name)
                entry.size = len(content)
                archive.addfile(entry, io.BytesIO(content))
    digest = hashlib.sha256(asset.read_bytes()).hexdigest()
    monkeypatch.setitem(pins, asset.name, digest)
    return module, pins, asset, data


def test_precedence(resolver, monkeypatch, tmp_path):
    module, _, _, data = resolver
    cached = module.resolve()
    assert cached.read_bytes() == data
    directory = tmp_path / "override"
    directory.mkdir()
    other = directory / module._member().name
    other.write_bytes(b"override")
    monkeypatch.setenv("ALLBLUE_LIB_DIR", str(directory))
    monkeypatch.setenv("ALLBLUE_BUILD_FROM_SOURCE", "1")
    assert module.resolve() == other
    other.unlink()
    with pytest.raises(FileNotFoundError):
        module.resolve()
    monkeypatch.delenv("ALLBLUE_LIB_DIR")
    monkeypatch.setattr(module, "_from_source", lambda cache, name: other)
    assert module.resolve() == other


def test_cache_races_and_corruption(resolver, monkeypatch):
    module, _, asset, data = resolver
    extract = module._reference().inspect_archive
    calls = []

    def counted(*args):
        calls.append(True)
        extract(*args)

    monkeypatch.setattr(module._reference(), "inspect_archive", counted)
    barrier = threading.Barrier(6)

    def resolve():
        barrier.wait(3)
        return module.resolve()

    with ThreadPoolExecutor(6) as pool:
        paths = [f.result(5) for f in [pool.submit(resolve) for _ in range(6)]]
    assert len(set(paths)) == len(calls) == 1
    result = paths[0]
    assert result.read_bytes() == data
    monkeypatch.setenv("ALLBLUE_OFFLINE", "1")
    assert module.resolve() == result
    result.write_bytes(b"broken")
    with pytest.raises(module._reference().OfflineCacheMissError, match="offline"):
        module.resolve()
    monkeypatch.delenv("ALLBLUE_OFFLINE")
    assert module.resolve().read_bytes() == data
    assert len(calls) == 2


def test_untrusted_or_incomplete_archive(resolver, monkeypatch):
    module, pins, asset, _ = resolver
    asset.write_bytes(b"damaged archive")
    with pytest.raises(module._reference().ChecksumMismatchError, match="Checksum mismatch"):
        module.resolve()
    monkeypatch.delitem(pins, asset.name)
    with pytest.raises(ValueError, match="No release SHA-256 pin"):
        module.resolve()
    monkeypatch.setitem(pins, asset.name, hashlib.sha256(asset.read_bytes()).hexdigest())
    with pytest.raises((zipfile.BadZipFile, tarfile.ReadError)):
        module.resolve()
    assert not list(module._reference().cache_dir().rglob(".complete"))


def test_release_pin_sync(tmp_path):
    root = Path(__file__).resolve().parents[3]
    script = root / "scripts/sync-sdk-hashes.py"
    manifest = tmp_path / "manifest.json"
    packages = {}
    for pkg in ("allblue", "allblue-hid"):
        package = Path("python") / pkg / "src" / pkg.replace("-", "_")
        dest = tmp_path / package
        dest.mkdir(parents=True)
        (dest / "_native_hashes.py").write_bytes((root / package / "_native_hashes.py").read_bytes())
        name = pkg.replace("-", "_")
        resolver = importlib.import_module(name + "._loader")
        reference = resolver._reference()
        pins = importlib.import_module(name + "._native_hashes").NATIVE_HASHES
        targets = {}
        for target in reference.SUFFIXES:
            asset = reference.asset_name(pkg, resolver.VERSION, target)
            if asset in pins:
                targets[target] = {"asset": asset, "sha256": pins[asset]}
        packages[pkg] = {"targets": targets}
    info = {"version": "0.2.10", "schema_version": 1, "base_download_url": "https://example.test",
            "packages": packages}
    manifest.write_text(json.dumps(info))
    cmd = [sys.executable, str(script), "--manifest", str(manifest), "--repo-root", str(tmp_path)]
    subprocess.run([*cmd, "--check"], check=True)
    for pkg in packages:
        target = "linux-x86_64-gnu"
        packages[pkg]["targets"] = {
            target: {"asset": f"{pkg}-v0.2.10-{target}.tar.gz", "sha256": "a" * 64}
        }
    manifest.write_text(json.dumps(info))
    subprocess.run(cmd, check=True)
    subprocess.run([*cmd, "--check"], check=True)
    for pkg in packages:
        file = tmp_path / "python" / pkg / "src" / pkg.replace("-", "_") / "_native_hashes.py"
        assert file.read_text().count(".tar.gz") == 1
        assert f'"{pkg}-v0.2.10-' in file.read_text()
