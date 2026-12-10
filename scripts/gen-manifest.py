#!/usr/bin/env python3
"""Generate the release manifest and standard checksum list for staged archives."""
import argparse
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import re
import tarfile
import zipfile

from allblue_resolver import (
    MIRROR,
    OHOS_SUFFIXES,
    PACKAGES,
    PROFILE_PACKAGES,
    VERSION,
    asset_name,
    inspect_archive,
    release_targets,
    sha256,
)


def timestamp(value):
    if value:
        moment = datetime.fromisoformat(value)
        if moment.utcoffset() is None:
            raise ValueError("--published-at requires a time zone")
    elif "SOURCE_DATE_EPOCH" in os.environ:
        moment = datetime.fromtimestamp(int(os.environ["SOURCE_DATE_EPOCH"]), timezone.utc)
    else:
        moment = datetime.now(timezone.utc)
    return moment.astimezone(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z")


def generate(args):
    if not VERSION.fullmatch(args.version):
        raise ValueError("Expected a numeric MAJOR.MINOR.PATCH version without leading zeroes")
    if not re.fullmatch(r"[a-fA-F0-9]{40}(?:[a-fA-F0-9]{24})?", args.commit):
        raise ValueError("--commit must be a hexadecimal Git object ID (40 or 64 digits)")
    packages = {pkg: {"targets": {}} for pkg in PACKAGES}
    profiles = {pkg: {"targets": {}} for pkg in PROFILE_PACKAGES}
    hashes = {}
    missing = []
    for pkg, info in (packages | profiles).items():
        for target in release_targets(pkg, split=True, ohos=True):
            is_base = pkg in PACKAGES and target in release_targets(pkg, split=False, ohos=False)
            is_split = args.require_splits and target in release_targets(pkg, split=True, ohos=False)
            is_ohos = args.require_ohos and pkg == "allblue" and target in OHOS_SUFFIXES
            required = is_base or is_split or is_ohos
            asset = asset_name(pkg, args.version, target)
            path = args.dist_dir / asset
            if not path.is_file():
                if required:
                    missing.append(asset)
                continue
            fields = inspect_archive(path, target, pkg)
            hashes[asset] = sha256(path)
            info["targets"][target] = {
                "asset": asset, "size_bytes": path.stat().st_size, "sha256": hashes[asset], **fields,
            }
    if (args.require_complete_matrix or args.require_splits or args.require_ohos) and missing:
        raise ValueError("Incomplete release matrix. Missing: " + ", ".join(missing))
    if not hashes:
        raise ValueError(f"No matching release archives in {args.dist_dir}")
    tag = f"v{args.version}"
    # SHA-256 repositories supply a full object ID; the v1 field carries its 40-hex prefix.
    manifest = {
        "schema_version": 1, "version": args.version, "tag": tag, "commit_sha": args.commit[:40].lower(),
        "abi_version": 1, "published_at": timestamp(args.published_at),
        "base_download_url": (args.base_url or f"{MIRROR}/{tag}").rstrip("/"),
        "packages": packages,
    }
    if any(info["targets"] for info in profiles.values()):
        manifest["profiles"] = {pkg: info for pkg, info in profiles.items() if info["targets"]}
    sums = "".join(f"{hashes[name]}  {name}\n" for name in sorted(hashes))
    (args.dist_dir / "SHA256SUMS.txt").write_bytes(sums.encode())
    (args.dist_dir / "manifest.json").write_bytes((json.dumps(manifest, indent=2, sort_keys=True) + "\n").encode())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--dist-dir", type=Path, required=True)
    parser.add_argument("--base-url", help="Download directory for this tag")
    parser.add_argument("--published-at")
    parser.add_argument("--require-complete-matrix", action="store_true")
    parser.add_argument("--require-splits", action="store_true")
    parser.add_argument("--require-ohos", action="store_true")
    try:
        generate(parser.parse_args())
    except (OSError, ValueError, tarfile.TarError, zipfile.BadZipFile) as exc:
        parser.exit(1, f"{exc}\n")


if __name__ == "__main__":
    main()
