"""Read back published registry metadata and verify downloadable payloads."""
import base64
import io
import tarfile
import hashlib
import json
from pathlib import Path
from urllib.request import Request, urlopen
import subprocess

from swift_dist import verify_manifest

from catalog import (CRATES, DART, GITHUB_PACKAGES_MAVEN_URL, LEGACY_MAVEN_URL, MAVEN, MAVEN_URL,
                     NPM, NUGET, PACKAGES, SOURCE_REMOTE, SWIFT_MIRROR, fetch,
                     has_published_ohos, has_published_splits, maven_path, metadata, ohos_pins, require)
from inspect_packages import dart_archive, native_linkage, assets, exact, maven_package, npm_dependencies, npm_tarball, nuget, release_dist, wheels


def document(url):
    return json.loads(fetch(url))


def anonymous_maven(artifact, version, dual_publish=False):
    for ext in ("pom", MAVEN[artifact]):
        relative = maven_path(artifact, version, ext)
        url = f"{MAVEN_URL}/{relative}"
        if dual_publish:
            require(fetch(url) == fetch(f"{LEGACY_MAVEN_URL}/{relative}"),
                    f"Maven mirrors disagree: {relative}")
            continue
        with urlopen(Request(url, method="HEAD"), timeout=20) as response:
            require(response.status == 200, f"Unexpected response for {url}: {response.status}")


def maven(artifact, version, dist, repo):
    for ext in ("pom", MAVEN[artifact]):
        relative = maven_path(artifact, version, ext)
        path = repo / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(fetch(f"{GITHUB_PACKAGES_MAVEN_URL}/{relative}"))
    maven_package(repo, artifact, version, dist)


def checked_file(directory, name, url, digest=None):
    data = fetch(url)
    if digest is not None:
        require(hashlib.sha256(data).hexdigest() == digest, f"SHA-256 mismatch: {name}")
    path = directory / name
    path.write_bytes(data)
    return path


def github(dist, version):
    tag = "v" + version
    release = document(f"https://api.github.com/repos/fewensa/allblue/releases/tags/{tag}")
    require(release["tag_name"] == tag and release["draft"] is False, "Release tag or visibility mismatch")
    entries = {entry["name"]: entry for entry in release["assets"]}
    require(len(entries) == len(release["assets"]), "Duplicate GitHub release assets")
    split = has_published_splits(version)
    ohos = has_published_ohos(version)
    exact(entries, [*assets(version, split, ohos), "manifest.json", "SHA256SUMS.txt"], tag)
    for name, entry in entries.items():
        digest = entry.get("digest") or ""
        expected = digest.removeprefix("sha256:") if digest.startswith("sha256:") else None
        checked_file(dist, name, entry["browser_download_url"], expected)
    release_dist(dist, version, require_splits=split, require_ohos=ohos)
    native_linkage(dist, version)


def crate(pkg, version):
    row = metadata("crates", pkg, version)
    require(row and row["name"] == pkg and not row["yanked"], f"Missing or yanked: {pkg}")
    data = fetch(f"https://static.crates.io/crates/{pkg}/{pkg}-{version}.crate")
    require(hashlib.sha256(data).hexdigest() == row["cksum"], f"Checksum mismatch: {pkg}")


def dart(pkg, version, dist=None):
    row = document(f"https://pub.dev/api/packages/{pkg}")["latest"]
    require(row["version"] == version and not row.get("retracted") and row["pubspec"]["name"] == pkg, pkg)
    data = fetch(row["archive_url"])
    require(hashlib.sha256(data).hexdigest() == row["archive_sha256"], pkg)
    ohos = has_published_ohos(version)
    expected_ohos = None
    if pkg == "allblue_flutter" and dist is not None and ohos:
        expected_ohos = ohos_pins(json.loads((dist / "manifest.json").read_bytes()))
        require(len(expected_ohos) == 2, "Missing OHOS archive hashes in manifest")
    with tarfile.open(fileobj=io.BytesIO(data)) as archive:
        dart_archive(archive, pkg, ohos_hashes=expected_ohos, require_ohos=ohos)


def npm(pkg, version, dist, temp):
    row = metadata("npm", pkg, version)
    require(row and row["name"] == pkg and row["version"] == version and not row.get("deprecated"), pkg)
    require("workspace:*" not in json.dumps(row), f"Unresolved dependency: {pkg}")
    npm_dependencies(pkg, row.get("dependencies", {}), version)
    record = row["dist"]
    attest = document(record["attestations"]["url"])
    require(any(a["predicateType"].startswith("https://slsa.dev/provenance/") for a in attest["attestations"]),
            f"No SLSA provenance: {pkg}")
    data = fetch(record["tarball"])
    integrity = "sha512-" + base64.b64encode(hashlib.sha512(data).digest()).decode()
    require(record["integrity"] == integrity, f"Integrity mismatch: {pkg}")
    path = temp / (pkg.split("/")[-1] + ".tgz")
    path.write_bytes(data)
    npm_tarball(path, pkg, version, dist)


def pypi(pkg, version, dist, temp):
    doc = document(f"https://pypi.org/pypi/{pkg}/{version}/json")
    require(doc["info"]["name"] == pkg and doc["info"]["version"] == version and not doc["info"]["yanked"], pkg)
    directory = temp / ("pypi-" + pkg)
    directory.mkdir(exist_ok=True)
    for row in doc["urls"]:
        name = row["filename"]
        require(name == Path(name).name and not row["yanked"], f"Invalid distribution: {name}")
        checked_file(directory, name, row["url"], row["digests"]["sha256"])
    wheels(directory, pkg, version, dist)


def dotnet(pkg, version, dist, temp):
    name = NUGET[pkg].lower()
    base = f"https://api.nuget.org/v3-flatcontainer/{name}"
    require(version in document(base + "/index.json")["versions"], name)
    reg = document(f"https://api.nuget.org/v3/registration5-gz-semver2/{name}/{version}.json")
    require(reg["listed"], f"Unlisted: {name}")
    path = temp / f"{name}.{version}.nupkg"
    path.write_bytes(fetch(f"{base}/{version}/{path.name}"))
    nuget(path, pkg, version, dist)


def go(version):
    tag = "v" + version
    info = document(f"https://proxy.golang.org/github.com/fewensa/allblue/go/@v/{tag}.info")
    require(info["Version"] == tag, "Go proxy version mismatch")
    tags = ["refs/tags/" + prefix + tag for prefix in ("", "go/")]
    output = subprocess.check_output(["git", "ls-remote", SOURCE_REMOTE, *tags, *(t+"^{}" for t in tags)], text=True, timeout=30)
    refs = dict(line.split()[::-1] for line in output.splitlines())
    commits = [refs.get(t+"^{}", refs[t]) for t in tags]
    require(commits[0] == commits[1], "Go tag does not point to release commit")


def swift(version, dist):
    repo = SWIFT_MIRROR
    ref = document(f"https://api.github.com/repos/{repo}/git/ref/tags/{version}")
    require(ref["ref"] == "refs/tags/" + version, "Missing Swift distribution tag")
    text = fetch(f"https://raw.githubusercontent.com/{repo}/{version}/Package.swift").decode()
    verify_manifest(text, json.loads((dist / "manifest.json").read_bytes()), version)
