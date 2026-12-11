#!/usr/bin/env python3
"""Verify staged release packages or their live registry counterparts."""
import argparse
import json
from pathlib import Path
import signal
import sys
import tempfile
import tarfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent / "release"))
from catalog import (CRATES, DART, LEGACY_MAVEN, MAVEN, NPM, NUGET, PACKAGES, VERSION, legacy_maven_ref,
                     dart_pins, has_published_splits, ohos_pins, require)
from inspect_packages import dart_archive, native_linkage, exact, maven_repo, npm_tarball, nuget, prebuilds, release_dist, wheels
import live
import swift_dist


def staged(root, version):
    dist = root / "release-dist"
    nodes = root / "node-prebuilds"
    yield "Release archives", lambda: release_dist(dist, version)
    yield "Native library linkage", lambda: native_linkage(dist, version)
    yield "Node addons", lambda: prebuilds(nodes)
    yield "Public Maven repository", lambda: maven_repo(root / "maven-dryrun-dist", version, dist)

    def packages():
        directory = root / "npm-dryrun-dist"
        names = {name.replace("@", "").replace("/", "-") + f"-{version}.tgz": name for name in NPM.values()}
        exact((p.name for p in directory.iterdir()), names, "npm tarballs")
        for file, name in names.items():
            npm_tarball(directory / file, name, version, dist, nodes)
            print(f"Verified staged npm package {name}@{version}", file=sys.stderr)
    yield "npm", packages
    for pkg, id in zip(PACKAGES, ("allblue", "hid")):
        yield f"PyPI {pkg}", lambda pkg=pkg, id=id: wheels(root / f"pypi-{id}-dist", pkg, version, dist)

    def nupkgs():
        directory = root / "nuget-dist"
        exact((p.name for p in directory.iterdir()), (f"{id}.{version}.nupkg" for id in NUGET.values()), "NuGet")
        for pkg, id in NUGET.items():
            nuget(directory / f"{id}.{version}.nupkg", pkg, version, dist)
    yield "NuGet", nupkgs
    def swift():
        directory = root / "swift-dist-readiness"
        receipt = json.loads((directory / "swift-dist-readiness.json").read_bytes())
        doc = json.loads((dist / "manifest.json").read_bytes())
        require(receipt == {"version": version, "products": list(swift_dist.pins(doc, version))},
                "Invalid Swift readiness")
        swift_dist.verify_manifest((directory / "Package.swift").read_text(), doc, version)
    yield "SwiftPM mirror", swift
    for registry, waves in (("crates", CRATES), ("dart", DART)):
        def readiness(registry=registry, waves=waves):
            file = registry + "-readiness"
            receipt = json.loads((root / file / (file + ".json")).read_bytes())
            expected = {"version": version, "packages": sum(map(list, waves), [])}
            if registry == "dart":
                doc = json.loads((dist / "manifest.json").read_bytes())
                expected_ohos = ohos_pins(doc)
                for pkg in expected["packages"]:
                    with tarfile.open(root / file / (pkg + ".tar.gz")) as archive:
                        dart_archive(archive, pkg, ohos_hashes=expected_ohos if pkg == "allblue_flutter" else None)
                    print(f"Verified staged Dart package {pkg}@{version}", file=sys.stderr)
                expected["hashes"] = {pkg: dart_pins(doc, pkg) for pkg in PACKAGES}
                if expected_ohos:
                    expected["hashes"]["allblue-ohos"] = expected_ohos
            require(receipt == expected,
                    f"Incomplete {registry} packaging checks")
            print(f"Verified {registry} readiness: {', '.join(receipt['packages'])}", file=sys.stderr)
        yield registry, readiness


def published(temp, version):
    dist = temp / "release-dist"
    dist.mkdir()
    yield "GitHub Release", lambda: live.github(dist, version)
    dual_publish = bool(legacy_maven_ref(version))
    for artifact in MAVEN:
        yield f"Anonymous Maven {artifact}", lambda artifact=artifact: live.anonymous_maven(artifact, version, dual_publish)
        yield f"GitHub Packages Maven {artifact}", lambda artifact=artifact: live.maven(artifact, version, dist, temp)
    for wave in CRATES:
        for pkg in wave:
            yield f"crates.io {pkg}", lambda pkg=pkg: live.crate(pkg, version)
    for wave in DART:
        for pkg in wave:
            yield f"pub.dev {pkg}", lambda pkg=pkg: live.dart(pkg, version, dist)
    for registry, packages, check in (("npm", NPM.values(), live.npm), ("PyPI", PACKAGES, live.pypi),
                                      ("NuGet", PACKAGES, live.dotnet)):
        for pkg in packages:
            yield f"{registry} {pkg}", lambda check=check, pkg=pkg: check(pkg, version, dist, temp)
    yield "Go tags and proxy", lambda: live.go(version)
    yield "SwiftPM mirror", lambda: live.swift(version, dist)


class Deadline(BaseException):
    pass


def verify(checks, retry):
    pending = dict(checks)
    results = dict.fromkeys(pending, "Deadline exceeded")
    delay = 2

    def expired(*_):
        raise Deadline()
    if retry:
        signal.signal(signal.SIGALRM, expired)
        signal.alarm(600)
    try:
        while pending:
            for name, check in list(pending.items()):
                try:
                    check()
                except Exception as exc:
                    results[name] = str(exc) or type(exc).__name__
                else:
                    results[name] = "Passed"
                    del pending[name]
            if not retry or not pending:
                break
            time.sleep(delay)
            delay = min(delay * 2, 30)
    except Deadline:
        pass
    finally:
        if retry:
            signal.alarm(0)
    return results, not pending


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True)
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--artifacts", type=Path, default=Path("artifacts"))
    parser.add_argument("--summary-file", type=Path)
    args = parser.parse_args()
    require(VERSION.fullmatch(args.version), "Invalid version")
    with tempfile.TemporaryDirectory() as temp:
        checks = staged(args.artifacts, args.version) if args.dry_run else published(Path(temp), args.version)
        results, ok = verify(checks, not args.dry_run)
    lines = ["| Target | Verification |", "| --- | --- |"]
    for name, result in results.items():
        result = " ".join(result.splitlines()).replace("|", "&#124;")
        lines.append(f"| {name} | {result} |")
    table = "\n".join(lines) + "\n"
    print(table, end="")
    if args.summary_file:
        with args.summary_file.open("a") as summary:
            summary.write(table)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
