"""Reference implementation for pinned ALLBlue release archives and native libraries."""
from contextlib import contextmanager
import errno
import hashlib
import http.client
import ntpath
import os
from pathlib import Path, PurePosixPath, PureWindowsPath
import platform
import plistlib
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import time
from urllib.error import HTTPError, URLError
from urllib.request import urlopen
import uuid
import zipfile


ROOT = Path(__file__).resolve().parents[1]
MIRROR = "https://github.com/fewensa/allblue/releases/download"
VERSION = re.compile(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}")
PACKAGES = ("allblue", "allblue-hid")
# Optional native distribution profiles. These are deliberately kept separate
# from PACKAGES so existing registry and SDK loops keep their v0.2.8 shape.
PROFILE_PACKAGES = ("allblue-wireless", "allblue-bluetooth", "allblue-net")
PROFILES = ("full", "wireless", "bluetooth", "net")
SUFFIXES = {
    "apple-xcframework": "apple-universal.xcframework.zip",
    "macos-universal": "macos-universal.tar.gz",
    **{f"windows-{a}": f"windows-{a}.zip" for a in ("x86_64", "i686", "aarch64")},
    **{f"linux-{a}": f"linux-{a}.tar.gz" for a in ("x86_64-gnu", "aarch64-gnu", "armv7-gnueabihf")},
    "android-universal": "android-universal.aar",
    "wasm32": "wasm32.tar.gz",
}
SPLIT_SUFFIXES = {
    "android-arm": "android-arm.aar",
    "android-arm64": "android-arm64.aar",
    "ios-xcframework": "ios.xcframework.zip",
}
OHOS_ABIS = ("arm64-v8a", "x86_64")
OHOS_LIBRARIES = ("liballblue.so", "liballblue_hid.so", "liballblue_ohos_napi.so")
OHOS_ARCHIVE_TARGETS = ("ohos-arm64-v8a", "ohos-x86_64")
OHOS_SUFFIXES = {
    "ohos-arm64-v8a": "ohos-arm64-v8a.tar.gz",
    "ohos-x86_64": "ohos-x86_64.tar.gz",
    "ohos-arkts": "ohos-arkts.har",
}
PROFILE_SUFFIXES = {
    "android-universal": SUFFIXES["android-universal"],
    "apple-xcframework": SUFFIXES["apple-xcframework"],
    **SPLIT_SUFFIXES,
}
ANDROID_ABIS = {
    "android-universal": ("arm64-v8a", "armeabi-v7a", "x86_64", "x86"),
    "android-arm": ("arm64-v8a", "armeabi-v7a"),
    "android-arm64": ("arm64-v8a",),
}
APPLE_TARGETS = ("apple-xcframework", "ios-xcframework")

SWIFT_BINARIES = {
    ("allblue", "apple-xcframework"): "ALLBlue",
    ("allblue-hid", "apple-xcframework"): "ALLBlueHid",
    ("allblue", "ios-xcframework"): "ALLBlueIOS",
    **{(pkg, target): "ALLBlue" + pkg.removeprefix("allblue-").title() + suffix
       for pkg in PROFILE_PACKAGES
       for target, suffix in (("apple-xcframework", ""), ("ios-xcframework", "IOS"))},
}


def manifest_targets(doc):
    return doc["packages"] | doc.get("profiles", {})


def dart_pins(doc, pkg):
    packages = manifest_targets(doc) if pkg == "allblue" else doc["packages"]
    names = (pkg, *PROFILE_PACKAGES) if pkg == "allblue" else (pkg,)
    return {row["asset"]: row["sha256"] for name in names
            for target, row in packages.get(name, {}).get("targets", {}).items()
            if target not in OHOS_SUFFIXES}


def ohos_pins(doc):
    targets = doc["packages"].get("allblue", {}).get("targets", {})
    return {targets[target]["asset"]: targets[target]["sha256"]
            for target in OHOS_ARCHIVE_TARGETS if target in targets}


def release_targets(pkg, split=True, ohos=False):
    if pkg == "allblue":
        targets = {**SUFFIXES, **SPLIT_SUFFIXES} if split else dict(SUFFIXES)
        if ohos:
            targets.update(OHOS_SUFFIXES)
        return targets
    if pkg == "allblue-hid":
        return {key: value for key, value in SUFFIXES.items() if key != "wasm32"}
    if pkg in PROFILE_PACKAGES:
        return PROFILE_SUFFIXES
    raise ValueError(f"Unknown package: {pkg}")


def asset_name(pkg, version, target):
    # Existing SDK callers probe each legacy suffix, including HID Wasm.
    suffixes = SUFFIXES if pkg == "allblue-hid" else release_targets(pkg, split=True, ohos=True)
    if not VERSION.fullmatch(version) or target not in suffixes:
        raise ValueError(f"Invalid asset: {pkg} {version} {target}")
    return f"{pkg}-v{version}-{suffixes[target]}"


def layout(pkg, target):
    """Return manifest path fields and the files required to exist in the archive."""
    base_pkg = "allblue" if pkg in PROFILE_PACKAGES else pkg
    stem = base_pkg.replace("-", "_")
    if target in APPLE_TARGETS:
        bundle = "ALLBlue.xcframework" if base_pkg == "allblue" else "ALLBlueHid.xcframework"
        return {"xcframework": bundle}, [f"{bundle}/Info.plist"]
    if target in ANDROID_ABIS:
        libs = [f"jni/{abi}/lib{stem}.so" for abi in ANDROID_ABIS[target]]
        return {"shared_libs": libs}, libs
    if target in OHOS_ARCHIVE_TARGETS:
        libs = [f"lib/{lib}" for lib in OHOS_LIBRARIES]
        headers = ["include/allblue/allblue.h", "include/allblue/allblue_hid.h", "include/allblue/allblue_ohos.h"]
        return {"shared_libs": libs, "header_dir": "include"}, [*libs, *headers]
    if target == "ohos-arkts":
        libs = [f"package/libs/{abi}/{lib}" for abi in OHOS_ABIS for lib in OHOS_LIBRARIES]
        required = [
            "package/oh-package.json5",
            "package/index.d.ts",
            "package/types/Public.d.ts",
            "package/src/main/cpp/types/liballblue_ohos_napi/oh-package.json5",
            "package/src/main/cpp/types/liballblue_ohos_napi/index.d.ts",
            *libs,
        ]
        return {"har": "package/oh-package.json5", "shared_libs": libs}, required
    if target == "wasm32":
        wasm = f"lib/{stem}_wasm.wasm"
        return {"wasm": wasm}, [wasm]
    if target.startswith("windows-"):
        fields = {"shared_lib": f"bin/{stem}.dll", "import_lib": f"lib/{stem}.dll.lib",
                  "static_lib": f"lib/{stem}_static.lib"}
    else:
        ext = "dylib" if target == "macos-universal" else "so"
        fields = {"shared_lib": f"lib/lib{stem}.{ext}", "static_lib": f"lib/lib{stem}.a"}
    return {**fields, "header_dir": "include"}, [*fields.values(), f"include/allblue/{stem}.h"]


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(65536), b""):
            digest.update(chunk)
    return digest.hexdigest()


def reserved_component(part):
    if hasattr(ntpath, "isreserved"):
        return ntpath.isreserved(part)
    return PureWindowsPath(part).is_reserved()


def safe_path(name):
    path = PurePosixPath(name)
    if (path.is_absolute() or ".." in path.parts or "\\" in name
            or any(":" in p or p.endswith((" ", ".")) or reserved_component(p)
                   or any(ord(c) < 32 for c in p) for p in path.parts)):
        raise ValueError(f"Unsafe archive path: {name!r}")
    return path


def inspect_archive(archive, target, pkg, destination=None):
    """Only materialize regular members. Create internal symlinks last in a private directory."""
    files, dirs, links = set(), set(), {}
    apple_info = None
    seen = set()
    is_tar = target.startswith(("linux-", "ohos-")) or target in ("macos-universal", "wasm32")
    with (tarfile.open(archive, "r:gz") if is_tar else zipfile.ZipFile(archive)) as container:
        for entry in container if is_tar else container.infolist():
            name = safe_path(entry.name if is_tar else entry.orig_filename)
            if is_tar:
                directory, link, regular = entry.isdir(), entry.issym(), entry.isreg()
            else:
                mode = stat.S_IFMT(entry.external_attr >> 16)
                directory, link = entry.is_dir(), mode == stat.S_IFLNK
                regular = mode in (0, stat.S_IFREG)
            if not name.parts and directory:
                continue
            key = name.as_posix().casefold()
            if key in seen or not name.parts or name.parts[0].casefold() == ".complete":
                raise ValueError(f"Duplicate or reserved archive path: {name}")
            seen.add(key)
            if directory:
                dirs.add(name)
            elif link:
                if not is_tar and entry.file_size > 4096:
                    raise ValueError(f"Oversized symlink: {name}")
                value = entry.linkname if is_tar else container.read(entry).decode()
                links[name] = safe_path(value)
            elif regular:
                files.add(name)
                if target == "ios-xcframework" and name.as_posix() == "ALLBlue.xcframework/Info.plist":
                    if entry.file_size > 65536:
                        raise ValueError("Oversized XCFramework Info.plist")
                    apple_info = plistlib.loads(container.read(entry))
                if destination is not None:
                    output = destination / name
                    output.parent.mkdir(parents=True, exist_ok=True)
                    stream = container.extractfile(entry) if is_tar else container.open(entry)
                    with stream, output.open("xb") as writer:
                        shutil.copyfileobj(stream, writer)
            else:
                raise ValueError(f"Unsupported member type: {name}")
    leaves = {str(p).casefold() for p in files | links.keys()}
    if any(str(p).casefold() in leaves for n in files | dirs | links.keys() for p in n.parents):
        raise ValueError("File or link used as an archive directory")
    fields, required = layout(pkg, target)
    if missing := set(map(PurePosixPath, required)) - files:
        raise ValueError(f"Missing payload in {archive.name}: {sorted(map(str, missing))}")
    if target in APPLE_TARGETS and not any(
        p.name == "PrivacyInfo.xcprivacy" for p in files
    ):
        raise ValueError(f"Missing privacy manifest in {archive.name}")
    if target in ANDROID_ABIS:
        actual = {name.parts[1] for name in files if len(name.parts) == 3 and name.parts[0] == "jni"}
        if actual != set(ANDROID_ABIS[target]):
            raise ValueError(f"Unexpected Android ABIs in {archive.name}: {sorted(actual)}")
    if target == "ohos-arkts":
        expected_libs = {f"package/libs/{abi}/{lib}" for abi in OHOS_ABIS for lib in OHOS_LIBRARIES}
        actual_libs = {name.as_posix() for name in files if name.as_posix().startswith("package/libs/") and name.suffix == ".so"}
        if actual_libs != expected_libs:
            raise ValueError(f"Unexpected OHOS HAR libraries in {archive.name}: {sorted(actual_libs - expected_libs)}")
    if target == "ios-xcframework":
        expected = {("ios", "", ("arm64",)), ("ios", "simulator", ("arm64", "x86_64"))}
        entries = apple_info["AvailableLibraries"]
        actual = {(entry["SupportedPlatform"], entry.get("SupportedPlatformVariant", ""),
                   tuple(sorted(entry["SupportedArchitectures"]))) for entry in entries}
        if actual != expected or len(entries) != len(expected):
            raise ValueError(f"Unexpected iOS slices in {archive.name}")
    if destination is not None:
        for name in dirs:
            (destination / name).mkdir(parents=True, exist_ok=True)
        for name, value in links.items():
            output = destination / name
            output.parent.mkdir(parents=True, exist_ok=True)
            output.symlink_to(str(value), target_is_directory=(output.parent / value).is_dir())
    return fields


class OfflineCacheMissError(RuntimeError):
    pass


class ChecksumMismatchError(RuntimeError):
    pass


@contextmanager
def locked(path):
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a+b") as lock:
        if os.name == "nt":
            import msvcrt
            lock.seek(0)
            while True:
                try:
                    msvcrt.locking(lock.fileno(), msvcrt.LK_LOCK, 1)
                    break
                except OSError as exc:
                    if exc.errno not in (errno.EACCES, errno.EDEADLK):
                        raise
        else:
            import fcntl
            fcntl.flock(lock, fcntl.LOCK_EX)
        yield  # Closing the file releases the OS lock, including on exceptions.


def host_target():
    arch = platform.machine().lower()
    arch = {"amd64": "x86_64", "arm64": "aarch64", "i386": "i686", "armv7l": "armv7"}.get(arch, arch)
    if sys.platform == "darwin":
        return "macos-universal"
    if sys.platform == "win32":
        return f"windows-{arch}"
    if sys.platform.startswith("linux"):
        return "linux-armv7-gnueabihf" if arch == "armv7" else f"linux-{arch}-gnu"
    raise ValueError(f"Unsupported host: {sys.platform} {arch}")


def cache_dir():
    if override := os.environ.get("ALLBLUE_CACHE_DIR"):
        return Path(override)
    if sys.platform == "darwin":
        return Path.home() / "Library/Caches/allblue"
    if os.name == "nt":
        return Path(os.environ["LOCALAPPDATA"]) / "allblue/cache"
    return Path.home() / ".cache/allblue"


def build_ffi(target_dir, triple=None, offline=False):
    cargo = shutil.which("cargo")
    if not cargo:
        raise RuntimeError("Install the Rust toolchain and put cargo on PATH to build ALLBlue.")
    command = [cargo, "build", "--manifest-path", str(ROOT / "rust/Cargo.toml"), "-p", "allblue-ffi",
               "-p", "allblue-hid-ffi", "--profile", "release-ffi", "--target-dir", str(target_dir)]
    if triple:
        command.extend(["--target", triple])
    if offline:
        command.append("--offline")
    env = dict(os.environ, CARGO_BUILD_JOBS="4")
    subprocess.run(command, cwd=ROOT, env=env, check=True)
    output = target_dir / (triple or "") / "release-ffi"
    slim = ROOT / "scripts/slim-staticlib.sh"
    for pkg in PACKAGES:
        stem = pkg.replace("-", "_")
        archive = output / f"lib{stem}.a"
        if archive.is_file() and slim.exists() and (not triple or "linux" in triple or "apple" in triple):
            args = [str(slim), "--crate", pkg, "--input", str(archive),
                    "--output", str(output / f"lib{stem}.slim.a")]
            subprocess.run(args + (["--target", triple] if triple else []), check=True, env=env)
    return output


def source_library(cache, version, pkg, target, primary):
    if target != host_target():
        raise ValueError(f"Source resolver requires a host target, got {target}")
    with locked(cache / ".lock"):
        output = build_ffi(Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "rust/target")).resolve(),
                           offline=True)
        built = output / primary.name
        if not built.is_file():
            raise FileNotFoundError(f"Cargo did not produce the requested {pkg} library: {built}")
        dest = cache / "from-source" / version / target
        dest.mkdir(parents=True, exist_ok=True)
        temp = dest / f"{primary.name}.{uuid.uuid4().hex}.tmp"
        try:
            shutil.copyfile(built, temp)
            os.replace(temp, dest / primary.name)
        finally:
            temp.unlink(missing_ok=True)
        return dest / primary.name


def verified(dest, primary):
    try:
        return (dest / ".complete").read_text("ascii").strip() == sha256(dest / primary)
    except (OSError, UnicodeError):
        return False


def download(url, archive):
    for delay in (0, 0.5, 1.5):
        time.sleep(delay)
        try:
            with urlopen(url, timeout=10) as response, archive.open("wb") as writer:
                if isinstance(response, http.client.HTTPResponse) and response.fp is not None:
                    response.fp.raw._sock.settimeout(60)
                shutil.copyfileobj(response, writer, 65536)
                if isinstance(response, http.client.HTTPResponse) and response.length:
                    raise http.client.IncompleteRead(b"", response.length)
            return
        except HTTPError as exc:
            exc.close()
            if not 500 <= exc.code < 600 or delay == 1.5:
                raise
        except (URLError, ConnectionError, TimeoutError, http.client.IncompleteRead):
            if delay == 1.5:
                raise


def resolve(version, pkg, target, pinned_sha256):
    """Return the host library path. A missing static pin selects the release checksum file."""
    asset = asset_name(pkg, version, target)
    fields, _ = layout(pkg, target)
    if "shared_lib" not in fields:
        raise ValueError(f"No desktop shared library for {target}")
    primary = Path(fields["shared_lib"])
    if override := os.environ.get("ALLBLUE_LIB_DIR"):
        library = Path(override) / primary.name
        if not library.is_file():
            raise FileNotFoundError(f"ALLBLUE_LIB_DIR is missing {library}")
        return library
    cache = cache_dir()
    if os.environ.get("ALLBLUE_BUILD_FROM_SOURCE", "").lower() in ("1", "true"):
        return source_library(cache, version, pkg, target, primary)
    dest = cache / f"v{version}" / pkg / target
    if verified(dest, primary):
        return dest / primary
    with locked(cache / f"v{version}-{pkg}-{target}.lock"):
        if verified(dest, primary):
            return dest / primary
        if os.environ.get("ALLBLUE_OFFLINE") == "1":
            raise OfflineCacheMissError(f"No verified offline cache at {dest}")
        staging = cache / "staging"
        staging.mkdir(exist_ok=True)
        nonce = f"{os.getpid()}.{uuid.uuid4().hex}"
        archive = staging / f"{asset}.tmp.{nonce}"
        mirror = os.environ.get("ALLBLUE_MIRROR_URL", MIRROR).rstrip("/")
        try:
            base = f"{mirror}/v{version}"
            if pinned_sha256 is None:
                download(f"{base}/SHA256SUMS.txt", archive)
                matches = [line.partition("  ")[0] for line in archive.read_text("ascii").splitlines()
                           if line.partition("  ")[2] == asset]
                if len(matches) != 1:
                    raise ChecksumMismatchError(f"Expected one checksum for {asset}")
                pinned_sha256 = matches[0]
            if not re.fullmatch("[0-9a-fA-F]{64}", pinned_sha256) or pinned_sha256 == "0"*64:
                raise ChecksumMismatchError(f"Invalid SHA-256 for {asset}")
            download(f"{base}/{asset}", archive)
            if sha256(archive) != pinned_sha256.lower():
                raise ChecksumMismatchError(f"Checksum mismatch for {asset}")
            with tempfile.TemporaryDirectory(dir=staging, prefix=f"extract.{nonce}.") as folder:
                extracted = Path(folder)
                inspect_archive(archive, target, pkg, extracted)
                with (extracted / ".complete").open("x", encoding="ascii") as marker:
                    marker.write(sha256(extracted / primary) + "\n")
                    marker.flush()
                    os.fsync(marker.fileno())
                dest.parent.mkdir(parents=True, exist_ok=True)
                if dest.exists():
                    shutil.rmtree(dest)
                os.replace(extracted, dest)
        finally:
            archive.unlink(missing_ok=True)
    return dest / primary


if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser(description="Build both FFI packages and slim host static archives.")
    parser.add_argument("--target")
    args = parser.parse_args()
    build_ffi(Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "rust/target")).resolve(), args.target)
