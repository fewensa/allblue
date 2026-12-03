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


def fresh_url(url):
    return url + ("&" if "?" in url else "?") + f"allblue_readback={time.time_ns()}"


def npm_published(name, version, tarball, diagnostic=None):
    def pending(reason, present):
        if diagnostic is not None:
            diagnostic["state"] = reason
        return False if present else None

    row = metadata("npm", name, version)
    if not row:
        return pending("exact version metadata is not indexed", False)
    require(row["name"] == name and row["version"] == version and not row.get("deprecated"),
            f"Invalid published npm version: {name} {version}")
    digest = hashlib.sha512(tarball.read_bytes()).digest()
    integrity = "sha512-" + base64.b64encode(digest).decode()
    record = row["dist"]
    require(record["integrity"] == integrity, f"Published npm tarball differs: {name} {version}")
    attest_url = record.get("attestations", {}).get("url")
    if not attest_url:
        return pending("exact version indexed; attestation URL is not indexed", True)
    try:
        published = fetch(fresh_url(record["tarball"]))
    except HTTPError as exc:
        if exc.code != 404:
            raise
        exc.close()
        return pending("exact version indexed; tarball is not downloadable", True)
    require(hashlib.sha512(published).digest() == digest, f"Npm tarball unavailable or corrupt: {name} {version}")
    try:
        attestations = json.loads(fetch(fresh_url(attest_url)))["attestations"]
    except HTTPError as exc:
        if exc.code != 404:
            raise
        exc.close()
        return pending("exact version and tarball ready; attestation is not indexed", True)
    if not attestations:
        return pending("exact version and tarball ready; attestation list is empty", True)
    subject = f"pkg:npm/{name.replace('@', '%40')}@{version}"
    expected = {"name": subject, "digest": {"sha512": digest.hex()}}
    provenance = [entry for entry in attestations
                  if entry["predicateType"].startswith("https://slsa.dev/provenance/")]
    if not provenance:
        return pending("exact version and tarball ready; SLSA attestation is not indexed", True)
    require(any(expected in json.loads(base64.b64decode(entry["bundle"]["dsseEnvelope"]["payload"]))["subject"]
                for entry in provenance), f"Missing matching npm provenance: {name} {version}")
    if diagnostic is not None:
        diagnostic["state"] = "verified tarball and SLSA provenance"
    print(f"Verified published npm tarball and provenance: {name} {version}", flush=True)
    return True


def wait_npm_publications(pending, version, seconds=1200):
    # One shared wait keeps a slow first package from blocking publication of
    # the rest, and caps total visibility time for the whole npm job.
    deadline = time.monotonic() + seconds
    states = {}
    while pending:
        for name, tarball in tuple(pending.items()):
            diagnostic = {}
            if npm_published(name, version, tarball, diagnostic):
                del pending[name]
                states.pop(name, None)
            elif states.get(name) != diagnostic["state"]:
                states[name] = diagnostic["state"]
                print(f"Waiting for npm {name} {version}: {diagnostic['state']}", flush=True)
        if not pending:
            return
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            detail = "; ".join(f"{name} {version}: {states[name]}" for name in pending)
            raise TimeoutError(f"npm publication readback did not converge within {seconds}s: {detail}")
        time.sleep(min(10, remaining))


def publish_npm(name, version, tarball, stage):
    state = npm_published(name, version, tarball)
    if state is True:
        return True
    if state is False:
        return False
    args = ("npm", "publish", str(tarball), "--provenance", "--access", "public")
    for attempt in range(4):
        if attempt:
            state = npm_published(name, version, tarball)
            if state is True:
                return True
            if state is False:
                return False
        with subprocess.Popen(args, cwd=stage, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              text=True, errors="replace") as process:
            lines = []
            for line in process.stdout:
                print(line, end="", flush=True)
                lines.append(line)
            status = process.wait()
        if status == 0:
            print(f"npm accepted {name} {version}; continuing ordered publication before registry readback",
                  flush=True)
            return False
        output = "".join(lines)
        error = subprocess.CalledProcessError(status, args, output=output)
        conflict = "TLOG_CREATE_ENTRY_ERROR" in output and "409" in output and "equivalent entry" in output
        state = npm_published(name, version, tarball)
        if state is True:
            return True
        if state is False:
            if conflict:
                return False
            raise error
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
    pending = {}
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
                if not publish_npm(name, version, tarball, stage):
                    pending[name] = tarball
    if pending:
        wait_npm_publications(pending, version)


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
