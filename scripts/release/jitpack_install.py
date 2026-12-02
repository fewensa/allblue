"""Install JVM modules and, for releases, checksum-verified AARs into Maven local."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
from urllib.error import HTTPError

from catalog import PACKAGES, VERSION, asset_name, fetch, require
from publish_maven import gradle_args, sync_hashes


def release_aars(version, directory):
    number = version.removeprefix("v")
    if not VERSION.fullmatch(number):
        return []
    tag = "v" + number
    base = f"https://github.com/fewensa/allblue/releases/download/{tag}"
    if version == number:
        # A bare version can also name a build without a published release.
        try:
            fetch(f"https://github.com/fewensa/allblue/releases/tag/{tag}")
        except HTTPError as exc:
            if exc.code != 404:
                raise
            exc.close()
            return []
    sums = {}
    for line in fetch(f"{base}/SHA256SUMS.txt").decode().splitlines():
        digest, name = line.split("  ")
        require(name not in sums, f"Duplicate checksum: {name}")
        sums[name] = digest
    manifest = directory / "manifest.json"
    manifest.write_bytes(fetch(f"{base}/manifest.json"))
    doc = json.loads(manifest.read_bytes())
    require(doc["version"] == number and doc["tag"] == tag, f"Wrong manifest for {tag}")
    pins = {row["asset"]: row["sha256"] for pkg in PACKAGES for row in doc["packages"][pkg]["targets"].values()}
    require(pins == sums, f"Manifest and SHA256SUMS.txt disagree for {tag}")
    paths = []
    for pkg in PACKAGES:
        name = asset_name(pkg, number, "android-universal")
        data = fetch(f"{base}/{name}")
        require(hashlib.sha256(data).hexdigest() == sums[name], f"SHA-256 mismatch: {name}")
        path = directory / name
        path.write_bytes(data)
        paths.append(path)
    sync_hashes(manifest)
    return paths


def install():
    version = os.environ.get("VERSION")
    group = os.environ.get("GROUP")
    # JitPack's multi-module group includes the repository artifact ID.
    if group == "com.github.fewensa":
        group += "." + (os.environ.get("ARTIFACT") or "allblue")
    with tempfile.TemporaryDirectory() as temp:
        aars = release_aars(version, Path(temp)) if version else []
        subprocess.run([*gradle_args(version, group, aars), "publishToMavenLocal"], check=True)


if __name__ == "__main__":
    install()
