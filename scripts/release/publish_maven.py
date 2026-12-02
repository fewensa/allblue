"""Publish the JVM components and verified Android release archives with Gradle."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from urllib.error import HTTPError

from catalog import MAVEN, PACKAGES, asset_name, maven_path, sha256
from inspect_packages import desktop_jni, maven_repo, release_dist
import live

ROOT = Path(__file__).resolve().parents[2]


def gradle_args(version=None, group=None, aars=()):
    args = [str(ROOT / "jvm/gradlew"), "--max-workers=4", "-p", str(ROOT / "jvm"), "-PallbluePublishing=true"]
    if version:
        args.append(f"-Pversion={version}")
    if group:
        args.append(f"-PallblueGroup={group}")
    for prop, path in zip(("allblueAndroidAar", "allblueHidAndroidAar"), aars):
        args.append(f"-P{prop}={path.resolve()}")
    return args


def sync_hashes(manifest):
    subprocess.run([sys.executable, ROOT / "scripts/sync-sdk-hashes.py", "--manifest", manifest], check=True)


def missing_tasks(version, dist, cache):
    tasks = []
    for artifact in MAVEN:
        try:
            live.maven(artifact, version, dist, cache)
        except HTTPError as exc:
            if exc.code != 404:
                raise
            exc.close()
            project = ":" + artifact if MAVEN[artifact] == "jar" else ""
            publication = {"allblue-android": "Android", "allblue-hid-android": "HidAndroid"}.get(artifact, "Sdk")
            tasks.append(f"{project}:publish{publication}PublicationToGitHubPackagesRepository")
        else:
            print(f"Verified existing io.allblue:{artifact}:{version}", flush=True)
    return tasks


def publish(version, dist, staging=None):
    release_dist(dist, version)
    sync_hashes(dist / "manifest.json")
    args = gradle_args(version, aars=[dist / asset_name(pkg, version, "android-universal") for pkg in PACKAGES])
    resources = Path("jni-resources").resolve()
    desktop_jni({p.relative_to(resources).as_posix(): p.read_bytes()
                 for p in resources.rglob("*") if p.is_file()})
    args.append(f"-PallblueJniResourcesDir={resources}")
    if staging is None:
        with tempfile.TemporaryDirectory() as cache:
            tasks = missing_tasks(version, dist, Path(cache))
        if tasks:
            subprocess.run([*args, *tasks], check=True)
        return
    staging.mkdir(parents=True)
    subprocess.run([*args, f"-Dmaven.repo.local={staging.resolve()}", "publishToMavenLocal"], check=True)
    # Maven local omits checksum sidecars. Include them in the uploaded repository.
    for artifact, ext in MAVEN.items():
        for suffix in ("pom", ext):
            path = staging / maven_path(artifact, version, suffix)
            Path(str(path) + ".sha256").write_text(sha256(path) + "\n")
    maven_repo(staging, version, dist)


if __name__ == "__main__":
    publish(os.environ["VERSION"], Path("dist"), Path("maven-repo") if os.environ["DRY_RUN"] == "true" else None)
