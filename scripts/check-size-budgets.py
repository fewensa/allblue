#!/usr/bin/env python3
"""Measure release artifacts against raw and compressed byte limits."""

import argparse
import gzip
import json
import os
from pathlib import Path
import plistlib
import shutil
import stat
import tempfile
import zipfile


KIB = 1024
MIB = 1024 * KIB
BUDGETS = {
    "shared": (450 * KIB, 220 * KIB),
    "static": (650 * KIB, 250 * KIB),
    "xcframework": (32 * MIB // 10, 14 * MIB // 10),
    # #379 core AAR, measured with the release NDK and four default ABIs.
    "aar": (1460 * KIB, 1460 * KIB),
    "wasm": (90 * KIB, 40 * KIB),
}
PROFILES = {
    "default": BUDGETS,
    # Full core limits include headroom for runner and linker variation.
    "linux-x86_64-core": {
        **BUDGETS,
        # #379: glibc 2.17 shared 603,656 -> 556,072 raw, 312,378 -> 288,488 gzip.
        # Slim static 703,282 -> 650,770 raw, 320,998 -> 296,705 gzip.
        "shared": (565 * KIB, 295 * KIB),
        "static": (670 * KIB, 308 * KIB),
    },
    "apple-core": {
        **BUDGETS,
        "shared": (650 * KIB, 345 * KIB),
        "static": (900 * KIB, 390 * KIB),
        "xcframework": (38 * MIB // 10, 157 * MIB // 100),
    },
    "linux-full": {
        **BUDGETS,
        "shared": (3 * MIB, 115 * MIB // 100),
        "static": (5 * MIB, 135 * MIB // 100),
    },
}
TYPES = {".so": "shared", ".dylib": "shared", ".dll": "shared", ".a": "static",
         ".lib": "static", ".xcframework": "xcframework", ".aar": "aar", ".wasm": "wasm"}
APPLE_SLICES = {
    ("ios", ""): {"arm64"},
    ("ios", "simulator"): {"arm64", "x86_64"},
    ("macos", ""): {"arm64", "x86_64"},
}


def framework_size(path, output):
    """Count regular payloads once and preserve versioned framework links in the ZIP."""
    if not path.is_dir():
        raise ValueError(f"Expected a framework directory: {path}")
    raw = 0
    with zipfile.ZipFile(output, "w", zipfile.ZIP_DEFLATED, compresslevel=9,
                         strict_timestamps=False) as archive:
        for entry in sorted(path.rglob("*")):
            name = entry.relative_to(path.parent).as_posix()
            if entry.is_symlink():
                target = os.fsencode(os.readlink(entry))
                link = zipfile.ZipInfo(name)
                link.create_system = 3
                link.external_attr = (stat.S_IFLNK | 0o777) << 16
                archive.writestr(link, target)
                raw += len(target)
            elif entry.is_file():
                archive.write(entry, name)
                raw += entry.stat().st_size
    return raw


def apple_slices(path):
    metadata = plistlib.loads((path / "Info.plist").read_bytes())
    expected_library = f"{path.stem}.framework"
    seen = set()
    for entry in metadata["AvailableLibraries"]:
        platform = (entry["SupportedPlatform"], entry.get("SupportedPlatformVariant", ""))
        identifier = entry["LibraryIdentifier"]
        arches = set(entry["SupportedArchitectures"])
        if (platform in seen or APPLE_SLICES.get(platform) != arches
                or Path(identifier).name != identifier or entry["LibraryPath"] != expected_library):
            raise ValueError(f"Unexpected XCFramework slice: {path}/{identifier}")
        framework = path / identifier / expected_library
        binary = framework / path.stem
        with binary.open("rb") as source:
            magic = source.read(8)
        expected = (b"!<arch>\n",) if len(arches) == 1 else (b"\xca\xfe\xba\xbe", b"\xca\xfe\xba\xbf")
        if not magic.startswith(expected):
            raise ValueError(f"Expected a static framework binary: {binary}")
        with tempfile.TemporaryFile() as output:
            raw = framework_size(framework, output)
            zipped = output.tell()
        seen.add(platform)
        yield dict(identifier=identifier, architectures=sorted(arches), raw_bytes=raw, zip_bytes=zipped)
    if seen != APPLE_SLICES.keys():
        raise ValueError(f"Missing device, simulator or macOS slice: {path}")


def measure(kind, path, budgets=BUDGETS, check_apple_layout=False):
    with tempfile.TemporaryFile() as output:
        if kind == "xcframework":
            raw = framework_size(path, output)
        else:
            raw = path.stat().st_size
            with path.open("rb") as source, gzip.GzipFile(fileobj=output, mode="wb",
                                                        compresslevel=9, mtime=0) as compressed:
                shutil.copyfileobj(source, compressed)
        compressed_size = output.tell()
    raw_limit, compressed_limit = budgets[kind]
    result = dict(type=kind, path=str(path), raw_bytes=raw, compressed_bytes=compressed_size,
                  raw_limit=raw_limit, compressed_limit=compressed_limit,
                  compression="zip" if kind == "xcframework" else "gzip",
                  passed=raw <= raw_limit and compressed_size <= compressed_limit)
    if kind == "xcframework" and check_apple_layout:
        result["slices"] = list(apple_slices(path))
    return result


def discover(path):
    kind = TYPES.get(path.suffix.lower())
    if kind:
        yield kind, path
    elif path.is_dir():
        for directory, children, files in os.walk(path):
            root = Path(directory)
            for name in sorted(children.copy()):
                if name.endswith(".xcframework"):
                    children.remove(name)
                    yield "xcframework", root / name
            for name in sorted(files):
                kind = TYPES.get(Path(name).suffix.lower())
                if kind:
                    yield kind, root / name
    else:
        raise ValueError(f"Unknown artifact type: {path}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", choices=PROFILES, default="default",
                        help="choose the budget profile for the supplied artifacts")
    parser.add_argument("--check-apple-layout", action="store_true",
                        help="verify and report static XCFramework slices")
    for kind in BUDGETS:
        parser.add_argument("--" + kind, action="append", type=Path, default=[], metavar="PATH")
    parser.add_argument("paths", type=Path, nargs="*", help="artifacts or a release directory")
    parser.add_argument("--json", action="store_true", help="print a JSON report")
    args = parser.parse_args()
    artifacts = [(kind, path) for kind in BUDGETS for path in getattr(args, kind)]
    try:
        for path in args.paths:
            artifacts.extend(discover(path))
        if not artifacts:
            parser.error("Supply at least one release artifact.")
        rows = [measure(kind, path, PROFILES[args.profile], args.check_apple_layout)
                for kind, path in dict.fromkeys(artifacts)]
    except (OSError, ValueError, KeyError) as error:
        parser.exit(2, f"{error}\n")
    if args.json:
        print(json.dumps(rows, indent=2))
    else:
        print("| Artifact | Raw bytes / limit | Compressed bytes / limit | Result |")
        print("| --- | ---: | ---: | --- |")
        for row in rows:
            result = "PASS" if row["passed"] else "FAIL"
            print(f"| {row['path']} | {row['raw_bytes']} / {row['raw_limit']} "
                  f"| {row['compressed_bytes']} / {row['compressed_limit']} "
                  f"({row['compression']}) | {result} |")
            for entry in row.get("slices", ()):
                arches = ", ".join(entry["architectures"])
                print(f"| {row['path']}/{entry['identifier']} ({arches}) | {entry['raw_bytes']} "
                      f"| {entry['zip_bytes']} (zip) | static slice |")
    return int(any(not row["passed"] for row in rows))


if __name__ == "__main__":
    raise SystemExit(main())
