"""Build registry distributions from verified release archives and platform addons."""
import base64
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
from urllib.error import HTTPError

from inspect_packages import npm_tarball
from catalog import ADDONS, DESKTOP, NPM, NUGET, PACKAGES, PLATFORMS, fetch, member, metadata, require


def run(*args, **kwargs):
    subprocess.run(args, check=True, **kwargs)


def stage_native(pkg, version, out, wheel):
    source = Path("python") / pkg if wheel else Path("dotnet/src") / NUGET[pkg]
    build = [sys.executable, "-m", "build", "--no-isolation", "--outdir", out, source]
    if wheel:
        run(*build, "--sdist")
    for target, (tag, rid) in DESKTOP.items():
        name, data = member(Path("dist"), pkg, version, target)
        with tempfile.TemporaryDirectory() as temp:
            directory = Path(temp) if wheel else source / "runtimes" / rid / "native"
            directory.mkdir(parents=True, exist_ok=True)
            (directory / name).write_bytes(data)
            if wheel:
                run(*build, "--wheel", env=dict(os.environ, ALLBLUE_WHEEL_TAG=tag,
                    ALLBLUE_LIB_DIR=str(directory), ALLBLUE_LIB_FILENAME=name))
    if wheel:
        run(sys.executable, "-m", "twine", "check", "--strict", *sorted(out.iterdir()))
    else:
        run("dotnet", "pack", source, "-c", "Release", "-o", out)


def rewrite_manifest(source, version):
    doc = json.loads(source.read_text())
    require(doc["version"] == version, f"Unexpected version in {source}")
    for key in ("dependencies", "devDependencies", "optionalDependencies", "peerDependencies"):
        for name, spec in doc.get(key, {}).items():
            if spec == "workspace:*" and name in NPM.values():
                doc[key][name] = version
    result = json.dumps(doc, indent=2) + "\n"
    require("workspace:*" not in result, f"Unresolved workspace dependency in {source}")
    return result


def npm_published(name, version, tarball):
    row = metadata("npm", name, version)
    if not row:
        return None
    require(row["name"] == name and row["version"] == version and not row.get("deprecated"),
            f"Invalid published npm version: {name} {version}")
    digest = hashlib.sha512(tarball.read_bytes()).digest()
    integrity = "sha512-" + base64.b64encode(digest).decode()
    record = row["dist"]
    require(record["integrity"] == integrity, f"Published npm tarball differs: {name} {version}")
    try:
        published = fetch(record["tarball"])
        attest_url = record.get("attestations", {}).get("url")
        if not attest_url:
            return False
        attestations = json.loads(fetch(attest_url))["attestations"]
    except HTTPError as exc:
        if exc.code != 404:
            raise
        exc.close()
        return False
    require(hashlib.sha512(published).digest() == digest, f"Npm tarball unavailable or corrupt: {name} {version}")
    if not attestations:
        return False
    subject = f"pkg:npm/{name.replace('@', '%40')}@{version}"
    expected = {"name": subject, "digest": {"sha512": digest.hex()}}
    require(any(entry["predicateType"].startswith("https://slsa.dev/provenance/") and
                expected in json.loads(base64.b64decode(entry["bundle"]["dsseEnvelope"]["payload"]))["subject"]
                for entry in attestations), f"Missing matching npm provenance: {name} {version}")
    print(f"Verified published npm tarball and provenance: {name} {version}", flush=True)
    return True


def wait_npm_published(name, version, tarball, seconds=120):
    deadline = time.monotonic() + seconds
    while True:
        if npm_published(name, version, tarball):
            return True
        if time.monotonic() >= deadline:
            return False
        time.sleep(5)


def publish_npm(name, version, tarball, stage):
    state = npm_published(name, version, tarball)
    if state is True:
        return
    if state is False:
        require(wait_npm_published(name, version, tarball),
                f"Published npm version lacks a readable artifact or provenance: {name} {version}")
        return
    args = ("npm", "publish", str(tarball), "--provenance", "--access", "public")
    for attempt in range(4):
        if attempt:
            state = npm_published(name, version, tarball)
            if state is True:
                return
            if state is False:
                require(wait_npm_published(name, version, tarball),
                        f"Published npm version lacks a readable artifact or provenance: {name} {version}")
                return
        with subprocess.Popen(args, cwd=stage, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              text=True, errors="replace") as process:
            lines = []
            for line in process.stdout:
                print(line, end="", flush=True)
                lines.append(line)
            status = process.wait()
        if status == 0:
            require(wait_npm_published(name, version, tarball),
                    f"npm publish returned success but registry artifact is absent: {name} {version}")
            return
        output = "".join(lines)
        error = subprocess.CalledProcessError(status, args, output=output)
        state = npm_published(name, version, tarball)
        if state is True:
            return
        if state is False:
            require(wait_npm_published(name, version, tarball),
                    f"Published npm version lacks a readable artifact or provenance: {name} {version}")
            return
        conflict = "TLOG_CREATE_ENTRY_ERROR" in output and "409" in output and "equivalent entry" in output
        if not conflict:
            raise error
        if attempt == 3:
            raise error
        delay = (5, 10, 20)[attempt]
        print(f"Rekor equivalent-entry conflict; {name} {version} is absent from npm. "
              f"Retrying fresh trusted publish in {delay}s ({attempt + 1}/3).", flush=True)
        time.sleep(delay)


def pack_npm(version, dry, out):
    npm_version = subprocess.check_output(["npm", "--version"], text=True).strip()
    require(tuple(map(int, npm_version.split("."))) >= (11, 5, 1), "npm >= 11.5.1 required")
    for pkg, name in NPM.items():
        source = Path("ts/packages") / pkg
        with tempfile.TemporaryDirectory() as tmp:
            stage = Path(tmp)
            (stage / "package.json").write_text(rewrite_manifest(source / "package.json", version))
            shutil.copyfile(source / "README.md", stage / "README.md")
            shutil.copyfile("LICENSE", stage / "LICENSE")
            shutil.copytree(source / "build", stage / "build", ignore=shutil.ignore_patterns("*.node", "native"))
            if pkg in ADDONS:
                (stage / "scripts").mkdir()
                shutil.copyfile(source / "scripts/install.cjs", stage / "scripts/install.cjs")
                for platform in PLATFORMS:
                    path = Path(platform) / ADDONS[pkg]
                    dest = stage / "prebuilds" / path
                    dest.parent.mkdir(parents=True)
                    shutil.copyfile(Path("node-prebuilds") / pkg / path, dest)
            if pkg == "web":
                file, data = member(Path("dist"), "allblue", version, "wasm32")
                (stage / "build" / file).write_bytes(data)
            if dry:
                run("npm", "pack", "--dry-run", cwd=stage)
            output = subprocess.check_output(["npm", "pack", "--json", "--pack-destination", out], cwd=stage)
            tarball = out / json.loads(output)[0]["filename"]
            if pkg in ("net", "allblue"):
                npm_tarball(tarball, name, version, Path("dist"))
            if not dry:
                publish_npm(name, version, tarball, stage)


if __name__ == "__main__":
    registry = sys.argv[1]
    version = os.environ["VERSION"]
    out = Path("packages").resolve()
    out.mkdir(exist_ok=True)
    if registry == "npm":
        pack_npm(version, os.environ["DRY_RUN"] == "true", out)
    elif registry == "nuget":
        for pkg in PACKAGES:
            stage_native(pkg, version, out, False)
    else:
        stage_native(sys.argv[2], version, out, True)
