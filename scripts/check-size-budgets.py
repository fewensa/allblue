#!/usr/bin/env python3
"""Measure release artifacts against the RFC-0002 raw and compressed byte limits."""

import argparse
import gzip
import json
import os
from pathlib import Path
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
    "aar": (18 * MIB // 10, 900 * KIB),
    "wasm": (90 * KIB, 40 * KIB),
}
PROFILES = {
    "default": BUDGETS,
    "linux-full": {
        **BUDGETS,
        "shared": (3 * MIB, 115 * MIB // 100),
        "static": (5 * MIB, 135 * MIB // 100),
    },
}
TYPES = {".so": "shared", ".dylib": "shared", ".dll": "shared", ".a": "static",
         ".lib": "static", ".xcframework": "xcframework", ".aar": "aar", ".wasm": "wasm"}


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


def measure(kind, path, budgets=BUDGETS):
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
    return dict(type=kind, path=str(path), raw_bytes=raw, compressed_bytes=compressed_size,
                raw_limit=raw_limit, compressed_limit=compressed_limit,
                compression="zip" if kind == "xcframework" else "gzip",
                passed=raw <= raw_limit and compressed_size <= compressed_limit)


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
                        help="use linux-full for the four-transport Linux bundle (default: RFC-0002)")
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
        rows = [measure(kind, path, PROFILES[args.profile]) for kind, path in dict.fromkeys(artifacts)]
    except (OSError, ValueError) as error:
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
    return int(any(not row["passed"] for row in rows))


if __name__ == "__main__":
    raise SystemExit(main())
