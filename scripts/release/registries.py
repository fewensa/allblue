"""Publish source packages in dependency order, or validate them without publishing."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import sys
import time
import tomllib

from catalog import CRATES, DART, metadata, require


def run(*args, cwd=None):
    subprocess.run(args, cwd=cwd, check=True)


def ready(registry, package, version):
    data = metadata(registry, package, version)
    if data:
        require(not data.get("yanked") and not data.get("retracted"), f"{package} {version} withdrawn")
    return bool(data)


def wait_wave(registry, wave, version):
    deadline = time.monotonic() + 300
    delay = 2
    while not all(ready(registry, pkg, version) for pkg in wave):
        if time.monotonic() >= deadline:
            raise TimeoutError(f"{registry} did not index {wave}")
        time.sleep(delay)
        delay = min(delay * 2, 20)


def publish(registry, version, dry, root=Path("."), hashes=None):
    waves = CRATES if registry == "crates" else DART
    packages = [pkg for wave in waves for pkg in wave]
    if registry == "crates":
        workspace = tomllib.loads(Path("rust/Cargo.toml").read_text())
        require(workspace["workspace"]["package"]["version"] == version, "Cargo version mismatch")
    if dry and registry == "crates":
        # Cargo's workspace packager resolves unpublished siblings from the same package set.
        args = [arg for pkg in packages for arg in ("-p", pkg)]
        run("cargo", "package", "--no-verify", *args, cwd="rust")
        for pkg in packages:
            require(Path(f"rust/target/package/{pkg}-{version}.crate").is_file(), f"Missing {pkg}")
    else:
        for wave in waves:
            for pkg in wave:
                if registry == "dart":
                    path = root / "dart/packages" / pkg
                    spec = (path / "pubspec.yaml").read_text().splitlines()
                    require(f"version: {version}" in spec and f"name: {pkg}" in spec, f"Invalid {pkg} manifest")
                if not dry and ready(registry, pkg, version):
                    continue
                if registry == "dart":
                    run("dart", "pub", "publish", "--dry-run" if dry else "--force", cwd=path)
                else:
                    run("cargo", "publish", "-p", pkg, cwd="rust")
            if not dry:
                wait_wave(registry, wave, version)
    if dry:
        receipt = {"version": version, "packages": packages}
        if registry == "dart":
            receipt["hashes"] = hashes
        Path(f"{registry}-readiness.json").write_text(json.dumps(receipt))


def publish_dart(version, dry):
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        shutil.copytree("dart", root / "dart", ignore=shutil.ignore_patterns(
            ".git", ".dart_tool", "build", "pubspec.lock"))
        run(sys.executable, "scripts/sync-sdk-hashes.py", "--manifest", "dist/manifest.json", "--repo-root", root)
        run("dart", "pub", "get", cwd=root / "dart")
        hashes = {}
        doc = json.loads(Path("dist/manifest.json").read_bytes())
        for name, pkg in (("allblue_core", "allblue"), ("allblue_hid", "allblue-hid")):
            path = root / "dart/packages" / name
            run("dart", "analyze", "--fatal-infos", cwd=path)
            text = (path / "lib/src/hook/native_hashes.dart").read_text()
            hashes[pkg] = dict(re.findall(r"^  '([^']+)': '([0-9a-f]{64})',$", text, re.M))
            expected = {r["asset"]: r["sha256"] for r in doc["packages"][pkg]["targets"].values()}
            require(hashes[pkg] == expected, f"Incorrect staged Dart hashes for {name}")
        publish("dart", version, dry, root, hashes)


if __name__ == "__main__":
    lock = Path("rust/Cargo.lock")
    cleanup = sys.argv[1] == "crates" and not lock.exists()
    try:
        version, dry = os.environ["VERSION"], os.environ["DRY_RUN"] == "true"
        if sys.argv[1] == "dart":
            publish_dart(version, dry)
        else:
            publish(sys.argv[1], version, dry)
    finally:
        if cleanup:
            lock.unlink(missing_ok=True)
