"""Publish the JVM components and verified Android release archives with Gradle."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from urllib.error import HTTPError

from catalog import ANDROID_MAVEN, LEGACY_MAVEN_BRANCH, MAVEN, PACKAGES, SOURCE_REMOTE, asset_name, legacy_maven_ref
from inspect_packages import desktop_jni, maven_repo, release_dist
import live
import publish_maven_repo as public

ROOT = Path(__file__).resolve().parents[2]


def gradle_args(version=None, group=None, aars=()):
    args = [str(ROOT / "jvm/gradlew"), "--max-workers=2", "-p", str(ROOT / "jvm"), "-PallbluePublishing=true"]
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
            publication = "Sdk"
            if MAVEN[artifact] == "aar":
                publication = "".join(part.title() for part in artifact.removeprefix("allblue-").split("-"))
            tasks.append(f"{project}:publish{publication}PublicationToGitHubPackagesRepository")
        else:
            print(f"Verified existing io.allblue:{artifact}:{version}", flush=True)
    return tasks


def publish(version, dist, staging, dry_run):
    release_dist(dist, version, require_splits=True)
    sync_hashes(dist / "manifest.json")
    args = gradle_args(version, aars=[dist / asset_name(pkg, version, "android-universal") for pkg in PACKAGES])
    for artifact, (package, target) in ANDROID_MAVEN.items():
        if target != "android-universal" or package not in PACKAGES:
            path = (dist / asset_name(package, version, target)).resolve()
            args.append(f"-PallblueAar-{artifact}={path}")
    resources = Path("jni-resources").resolve()
    desktop_jni({p.relative_to(resources).as_posix(): p.read_bytes()
                 for p in resources.rglob("*") if p.is_file()})
    args.append(f"-PallblueJniResourcesDir={resources}")
    public.checkout(staging)
    mirror = staging / "maven"
    with tempfile.TemporaryDirectory() as cache:
        local = Path(cache) / "artifacts"
        subprocess.run([*args, f"-Dmaven.repo.local={local}", "publishToMavenLocal"], check=True)
        public.stage(local, mirror, version, dry_run)
        maven_repo(mirror, version, dist)
        legacy = Path(cache) / LEGACY_MAVEN_BRANCH
        legacy_commit = legacy_maven_ref(version)
        if legacy_commit:
            public.checkout(legacy, SOURCE_REMOTE, LEGACY_MAVEN_BRANCH, commit=legacy_commit)
            public.stage(mirror, legacy, version, dry_run)
            maven_repo(legacy, version, dist)
        if dry_run:
            return
        tasks = missing_tasks(version, dist, Path(cache) / "github-packages")
        if tasks:
            subprocess.run([*args, *tasks], check=True)
        public.push(staging, version, public.MIRROR_SSH, prefix=Path("maven"))
        if legacy_commit:
            public.push(legacy, version, SOURCE_REMOTE, LEGACY_MAVEN_BRANCH)


if __name__ == "__main__":
    publish(os.environ["VERSION"], Path("dist"), Path("maven-repo"), os.environ["DRY_RUN"] == "true")
