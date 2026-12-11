"""Registry package order and the desktop archive to package-platform mappings."""
import gzip
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import time
from urllib.error import HTTPError
from urllib.request import Request, urlopen
from xml.etree import ElementTree
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from allblue_resolver import (
    ANDROID_ABIS,
    OHOS_ABIS,
    OHOS_ARCHIVE_TARGETS,
    OHOS_LIBRARIES,
    OHOS_SUFFIXES,
    PACKAGES,
    PROFILE_PACKAGES,
    PROFILE_SUFFIXES,
    SUFFIXES,
    VERSION,
    asset_name,
    dart_pins,
    layout,
    ohos_pins,
    release_targets,
    sha256,
)

CRATES = (
    ("allblue-open", "allblue-pal"),
    ("allblue-core", "allblue-wasm"),
    ("allblue-ble", "allblue-classic", "allblue-usb", "allblue-net", "allblue-hid"),
    ("allblue-serial", "allblue-hid-ffi"),
    ("allblue",),
    ("allblue-ffi",),
)
DART = (
    ("allblue_core", "allblue_hid"),
    ("allblue_ble", "allblue_classic", "allblue_usb", "allblue_serial", "allblue_net", "allblue_flutter"),
    ("allblue",),
)
NPM = {"core": "@allbluex/core", "node": "@allbluex/node", "web": "@allbluex/web",
       "net": "@allbluex/net", "miniapp": "@allbluex/miniapp", "hid": "@allbluex/hid", "allblue": "allbluex"}
ADDONS = {"node": "allblue_node.node", "hid": "allblue_hid_node.node"}
PLATFORMS = [f"{os}-{arch}" for os in ("linux", "darwin", "win32") for arch in ("x64", "arm64")]
DESKTOP = {
    "linux-x86_64-gnu": ("manylinux2014_x86_64", "linux-x64"),
    "linux-aarch64-gnu": ("manylinux2014_aarch64", "linux-arm64"),
    "linux-armv7-gnueabihf": ("manylinux2014_armv7l", "linux-arm"),
    "macos-universal": ("macosx_11_0_universal2", "osx"),
    "windows-x86_64": ("win_amd64", "win-x64"),
    "windows-aarch64": ("win_arm64", "win-arm64"),
    "windows-i686": ("win32", "win-x86"),
}
NUGET = {"allblue": "ALLBlue", "allblue-hid": "ALLBlue.Hid"}
MAVEN = {f"allblue-{name}": "jar" for name in ("api", "jni", "java", "kotlin", "hid")}
ANDROID_MAVEN = {
    "allblue-android": ("allblue", "android-universal"),
    "allblue-hid-android": ("allblue-hid", "android-universal"),
}
for profile in ("full", "wireless", "bluetooth", "net"):
    package = "allblue" if profile == "full" else f"allblue-{profile}"
    coordinate = "allblue-android" if profile == "full" else f"allblue-android-{profile}"
    for abi in ("universal", "arm", "arm64"):
        artifact = coordinate if abi == "universal" else f"{coordinate}-{abi}"
        ANDROID_MAVEN[artifact] = (package, f"android-{abi}")
MAVEN.update(dict.fromkeys(ANDROID_MAVEN, "aar"))
LEGACY_MAVEN = tuple(artifact for artifact in MAVEN if artifact not in ANDROID_MAVEN
                     or artifact in ("allblue-android", "allblue-hid-android"))


def has_published_splits(version):
    return tuple(map(int, version.split("."))) > (0, 2, 8)


def has_published_ohos(version):
    return tuple(map(int, version.split("."))) >= (0, 3, 0)


MAVEN_URL = "https://raw.githubusercontent.com/fewensa/allblue-release/main/maven"
GITHUB_PACKAGES_MAVEN_URL = "https://maven.pkg.github.com/fewensa/allblue"
LEGACY_MAVEN_BRANCH = "maven-repo"
LEGACY_MAVEN_URL = f"https://raw.githubusercontent.com/fewensa/allblue/{LEGACY_MAVEN_BRANCH}"
SOURCE_REMOTE = "https://github.com/fewensa/allblue.git"
SWIFT_MIRROR = "fewensa/allblue-release"


def legacy_maven_ref(version):
    if not version.startswith("0.4."):
        return None
    result = subprocess.check_output(
        ["git", "ls-remote", SOURCE_REMOTE, f"refs/heads/{LEGACY_MAVEN_BRANCH}"],
        text=True, timeout=30,
    )
    if version == "0.4.0":
        require(result, "Legacy Maven branch is required for 0.4.0")
    if not result:
        return None
    commit, _ = result.split()
    if version != "0.4.0":
        # A patch uses the second slot only after its artifacts land on the legacy branch.
        root = LEGACY_MAVEN_URL.rsplit("/", 1)[0]
        metadata = ElementTree.fromstring(fetch(f"{root}/{commit}/io/allblue/allblue-api/maven-metadata.xml"))
        versions = [node.text for node in metadata.findall("./versioning/versions/version")]
        require(versions and all(v and VERSION.fullmatch(v) for v in versions), "Invalid legacy Maven versions")
        if any(v.startswith("0.4.") and v not in ("0.4.0", version) for v in versions):
            return None
    return commit


def maven_path(artifact, version, ext):
    return f"io/allblue/{artifact}/{version}/{artifact}-{version}.{ext}"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def member(dist, pkg, version, target):
    archive = dist / asset_name(pkg, version, target)
    fields, _ = layout(pkg, target)
    path = fields["wasm" if target == "wasm32" else "shared_lib"]
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive) as container:
            data = container.read(path)
    else:
        with tarfile.open(archive) as container:
            data = container.extractfile(path).read()
    require(data, f"Empty archive member: {path}")
    return Path(path).name, data


def fetch(url):
    request = Request(url, headers={"User-Agent": "allblue-release-verifier/1.0",
                                    "Cache-Control": "no-cache", "Pragma": "no-cache"})
    if url.startswith("https://api.github.com/"):
        request.add_header("Accept", "application/vnd.github+json")
    if url.startswith(("https://api.github.com/", "https://maven.pkg.github.com/")):
        token = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN")
        if token:
            request.add_unredirected_header("Authorization", "Bearer " + token)
        elif url.startswith("https://maven.pkg.github.com/"):
            raise ValueError("GitHub Packages Maven requires GH_TOKEN or GITHUB_TOKEN with read:packages")
    try:
        handle = urlopen(request, timeout=20)
    except HTTPError as exc:
        if exc.code in (401, 403) and url.startswith("https://maven.pkg.github.com/"):
            exc.close()
            raise ValueError("GitHub Packages Maven denied access; check the token's read:packages permission") from exc
        raise
    with handle as response:
        require(response.status == 200, f"Unexpected response for {url}: {response.status}")
        data = response.read()
        if response.headers.get("Content-Encoding", "").lower() == "gzip":
            return gzip.decompress(data)
        return data


def metadata(registry, pkg, version):
    try:
        if registry == "crates":
            url = f"https://index.crates.io/{pkg[:2]}/{pkg[2:4]}/{pkg}"
            entries = map(json.loads, fetch(url).splitlines())
            return next((e for e in entries if e["vers"] == version), None)
        if registry == "dart":
            doc = json.loads(fetch(f"https://pub.dev/api/packages/{pkg}"))
            return next((e for e in doc["versions"] if e["version"] == version), None)
        # Ask the registry edge for a fresh exact-version read during publish
        # propagation. fetch also sends no-cache headers for every request.
        return json.loads(fetch(f"https://registry.npmjs.org/{pkg}/{version}?allblue_readback={time.time_ns()}"))
    except HTTPError as exc:
        if exc.code != 404:
            raise
        exc.close()
        return None
