"""Publish source packages in dependency order, or validate them without publishing."""
from datetime import datetime, timezone
from email.utils import parsedate_to_datetime
import hashlib
import json
from math import ceil
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import tarfile
import sys
import time
import tomllib
from urllib.error import HTTPError

from inspect_packages import dart_archive
from catalog import dart_pins, ohos_pins, CRATES, DART, fetch, metadata, require


def run(*args, cwd=None, env=None):
    subprocess.run(args, cwd=cwd, env=env, check=True)


def ready(registry, package, version):
    data = metadata(registry, package, version)
    if data:
        require(not data.get("yanked") and not data.get("retracted"), f"{package} {version} withdrawn")
    return bool(data)


def wait_wave(registry, wave, version):
    deadline = time.monotonic() + (720 if registry == "dart" else 300)
    delay = 2
    while True:
        indexed = all(dart_ready(pkg, version) for pkg in wave) if registry == "dart" else all(
            ready(registry, pkg, version) for pkg in wave)
        if indexed and (registry != "dart" or dart_resolves(wave, version)):
            return
        if time.monotonic() >= deadline:
            raise TimeoutError(f"{registry} did not make {wave} {version} downloadable and resolvable")
        time.sleep(delay)
        delay = min(delay * 2, 20)


def dart_ready(pkg, version):
    row = metadata("dart", pkg, version)
    if not row:
        return None
    require(not row.get("retracted") and row["pubspec"]["name"] == pkg,
            f"Invalid or retracted pub version: {pkg} {version}")
    try:
        data = fetch(row["archive_url"])
    except HTTPError as exc:
        if exc.code != 404:
            raise
        exc.close()
        return False
    require(hashlib.sha256(data).hexdigest() == row["archive_sha256"],
            f"Pub archive checksum mismatch: {pkg} {version}")
    return True


def dart_resolves(wave, version):
    # A new cache on every probe avoids a cached pubspec or archive masking an
    # index delay. This is the same hosted resolver used by downstream users.
    tools = ("dart", "flutter") if "allblue_core" in wave else (
        ("flutter",) if "allblue_flutter" in wave else ("dart",))
    return all(dart_resolves_with(tool, wave, version) for tool in tools)


def dart_resolves_with(command, wave, version):
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        flutter = command == "flutter"
        dependencies = "  flutter:\n    sdk: flutter\n" if flutter else ""
        dependencies += "".join(f"  {pkg}: {version}\n" for pkg in wave)
        (root / "pubspec.yaml").write_text(
            "name: allblue_release_probe\nversion: 0.0.0\n"
            "environment:\n  sdk: '>=3.6.0 <4.0.0'\n"
            "dependencies:\n" + dependencies)
        result = subprocess.run([command, "pub", "get"], cwd=root,
                                env=dict(os.environ, PUB_CACHE=str(root / "pub-cache")),
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        if result.returncode:
            print(f"Hosted {command} resolver still cannot install {wave} {version}:\n"
                  f"{result.stdout[-3000:]}", flush=True)
        return result.returncode == 0


def crate_retry_delay(output, now, attempt):
    match = re.search(
        r"Please try again after \(?(\w{3}, \d{1,2} \w{3} \d{4} \d{2}:\d{2}:\d{2} (?:[+-]\d{4}|\w+))",
        output,
    )
    if match:
        try:
            retry_at = parsedate_to_datetime(match[1])
        except ValueError:
            pass
        else:
            if retry_at.tzinfo is None:
                retry_at = retry_at.replace(tzinfo=timezone.utc)
            return min(900, max(15, ceil(retry_at.timestamp() - now) + 5))
    backoff = (60, 120, 300, 600)
    return backoff[min(attempt, len(backoff) - 1)]


def publish_crate(pkg, version):
    args = ("cargo", "publish", "-p", pkg)
    max_retries = 6
    for attempt in range(max_retries + 1):
        with subprocess.Popen(args, cwd="rust", stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              text=True, errors="replace") as process:
            lines = []
            for line in process.stdout:
                print(line, end="", flush=True)
                lines.append(line)
            status = process.wait()
        if status == 0:
            return

        output = "".join(lines)
        error = subprocess.CalledProcessError(status, args, output=output)
        if re.search(r"\bcrate version\b[^\n]*\bis already uploaded\b", output, re.I):
            if ready("crates", pkg, version):
                return
            raise error
        if attempt == max_retries or not re.search(r"\b429\b|too many requests", output, re.I):
            raise error

        now = time.time()
        delay = crate_retry_delay(output, now, attempt)
        until = datetime.fromtimestamp(now + delay, timezone.utc)
        print(f"Rate limited by crates.io for {pkg}; waiting {delay}s until {until:%Y-%m-%d %H:%M:%S UTC}...",
              flush=True)
        time.sleep(delay)
        if ready("crates", pkg, version):
            return


def require_no_dart_warnings(pkg, output):
    summaries = re.findall(r"(?m)^ *(?:(?:MSG :|\|) )?(Package has (\d+) warnings?(?: and \d+ hints?)?\.)$", output)
    require(len(summaries) == 1, f"{pkg} dry-run did not report a unique warning count")
    summary, warnings = summaries[0]
    require(int(warnings) == 0, f"{pkg} dry-run reported warnings: {summary}")


def stage_dart_archive(path, pkg, version, *, ohos_hashes=None):
    # Pub lists the exact archive inputs in verbose dry-run output, including its ignore rules.
    tool = "flutter" if pkg == "allblue_flutter" else "dart"
    overrides = path / "pubspec_overrides.yaml"
    if pkg == "allblue_flutter":
        # Flutter is outside the Dart workspace and needs the unpublished core during staging.
        core = (path.parent / "allblue_core" / "pubspec.yaml").read_text().splitlines()
        require("name: allblue_core" in core and f"version: {version}" in core,
                f"Expected staged allblue_core {version} for {pkg}")
        with overrides.open("x") as file:
            file.write("dependency_overrides:\n  allblue_core:\n    path: ../allblue_core\n")
    try:
        result = subprocess.run([tool, "pub", "publish", "--dry-run", "--verbose"], cwd=path,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    finally:
        if pkg == "allblue_flutter":
            overrides.unlink(missing_ok=True)
    if result.returncode:
        diagnostics = [line for line in result.stdout.splitlines()
                       if line.startswith(("ERR ", "MSG ", "    | * ", "version solving failed"))]
        raise RuntimeError(f"{pkg} publish dry-run failed: " + "\n".join(diagnostics[-20:]))
    if pkg in ("allblue_net", "allblue_flutter"):
        require_no_dart_warnings(pkg, result.stdout)
    print(f"Verified pub publish dry-run for {pkg}", flush=True)
    lines = iter(result.stdout.splitlines())
    require(any("Creating .tar.gz stream containing:" in line for line in lines), f"No pub archive list: {pkg}")
    out = Path("dart-readiness")
    out.mkdir(exist_ok=True)
    target = out / (pkg + ".tar.gz")
    with tarfile.open(target, "w:gz") as archive:
        for line in lines:
            if not line.startswith("    | "):
                break
            member = (path / line[6:]).resolve()
            relative = member.relative_to(path.resolve())
            if relative.name != overrides.name and member.is_file():
                archive.add(member, arcname=relative, recursive=False)
    with tarfile.open(target) as archive:
        dart_archive(archive, pkg, ohos_hashes=ohos_hashes if pkg == "allblue_flutter" else None)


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
                if not dry:
                    state = dart_ready(pkg, version) if registry == "dart" else ready(registry, pkg, version)
                    if state:
                        print(f"Verified existing {registry} version {pkg} {version}", flush=True)
                        continue
                    if registry == "dart" and state is False:
                        print(f"Waiting for previously uploaded {pkg} {version} archive and resolver", flush=True)
                        wait_wave("dart", (pkg,), version)
                        continue
                if registry == "dart":
                    if dry:
                        ohos_expected = (hashes or {}).get("allblue-ohos")
                        stage_dart_archive(path, pkg, version, ohos_hashes=ohos_expected)
                    else:
                        tool = "flutter" if pkg == "allblue_flutter" else "dart"
                        with tempfile.TemporaryDirectory() as pub_cache:
                            run(tool, "pub", "publish", "--force", cwd=path,
                                env=dict(os.environ, PUB_CACHE=pub_cache))
                else:
                    publish_crate(pkg, version)
            if not dry:
                wait_wave(registry, wave, version)
    if dry:
        receipt = {"version": version, "packages": packages}
        if registry == "dart":
            receipt["hashes"] = hashes
        directory = Path("dart-readiness" if registry == "dart" else ".")
        (directory / f"{registry}-readiness.json").write_text(json.dumps(receipt))


def publish_dart(version, dry):
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        shutil.copytree("dart", root / "dart", ignore=shutil.ignore_patterns(
            ".git", ".dart_tool", "build", "pubspec.lock"))
        # Take the platform bridges from the release commit, including any fixes
        # made after the checkout copies in allblue_flutter were refreshed.
        android = Path("platforms/android/src/main/java/io/allblue/android")
        bridge = root / "dart/packages/allblue_flutter/android/src/main/java/io/allblue/android"
        shutil.rmtree(bridge)
        shutil.copytree(android, bridge)
        ohos_ets = root / "dart/packages/allblue_flutter/ohos/src/main/ets"
        plugin_ets = (ohos_ets / "AllblueFlutterPlugin.ets").read_bytes()
        shutil.rmtree(ohos_ets)
        shutil.copytree("platforms/ohos/src/main/ets", ohos_ets)
        (ohos_ets / "AllblueFlutterPlugin.ets").write_bytes(plugin_ets)
        ohos_types = root / "dart/packages/allblue_flutter/ohos/src/main/cpp/types"
        shutil.rmtree(ohos_types)
        shutil.copytree("platforms/ohos/src/main/cpp/types", ohos_types)
        run(sys.executable, "scripts/sync-sdk-hashes.py", "--manifest", "dist/manifest.json", "--repo-root", root)
        run("dart", "pub", "get", cwd=root / "dart")
        hashes = {}
        doc = json.loads(Path("dist/manifest.json").read_bytes())
        for name, pkg in (("allblue_core", "allblue"), ("allblue_hid", "allblue-hid")):
            path = root / "dart/packages" / name
            run("dart", "analyze", "--fatal-infos", cwd=path)
            text = (path / "lib/src/hook/native_hashes.dart").read_text()
            hashes[pkg] = dict(re.findall(r"^  '([^']+)': '([0-9a-f]{64})',$", text, re.M))
            expected = dart_pins(doc, pkg)
            require(hashes[pkg] == expected, f"Incorrect staged Dart hashes for {name}")
        expected_ohos = ohos_pins(doc)
        if expected_ohos:
            ohos_text = (root / "dart/packages/allblue_flutter/ohos/native_hashes.ts").read_text()
            hashes["allblue-ohos"] = dict(re.findall(r'"([^"]+)":\s*"([0-9a-f]{64})"', ohos_text))
            require(hashes["allblue-ohos"] == expected_ohos, "Incorrect staged Flutter OHOS hashes")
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
