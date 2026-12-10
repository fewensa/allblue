#!/usr/bin/env python3
"""Synchronize SDK release pins. Use --check for a read-only drift check."""
import argparse
import json
from pathlib import Path
import re
import sys
from urllib.parse import urlsplit

from allblue_resolver import (
    OHOS_ARCHIVE_TARGETS,
    OHOS_SUFFIXES,
    PACKAGES,
    ROOT,
    SUFFIXES,
    SWIFT_BINARIES,
    VERSION,
    asset_name,
    manifest_targets,
)


# Each optional package owns its copy; the shared registries carry both packages.
OUTPUTS = (
    ("c", "c/cmake/ALLBlueHashes.cmake", None),
    ("dart", "dart/packages/allblue_core/lib/src/hook/native_hashes.dart", "allblue"),
    ("go", "go/internal/nativefetch/hashes.go", None),
    ("python", "python/allblue/src/allblue/_native_hashes.py", "allblue"),
    ("ts", "ts/packages/node/src/native_hashes.ts", "allblue"),
    ("jvm", "jvm/allblue-jni/src/main/resources/io/allblue/native-hashes.properties", None),
    ("zig", "zig/build.zig.zon", None),
    ("dotnet", "dotnet/eng/NativeArtifactHashes.props", None),
    ("", "Package.swift", None),
    ("swift", "swift/Package.swift", None),
    ("dart/packages/allblue_hid", "dart/packages/allblue_hid/lib/src/hook/native_hashes.dart", "allblue-hid"),
    ("dart/packages/allblue_flutter/ohos", "dart/packages/allblue_flutter/ohos/native_hashes.ts", "allblue-ohos"),
    ("python/allblue-hid", "python/allblue-hid/src/allblue_hid/_native_hashes.py", "allblue-hid"),
    ("ts/packages/hid", "ts/packages/hid/src/native_hashes.ts", "allblue-hid"),
    ("dotnet/src/ALLBlue/Resolver", "dotnet/src/ALLBlue/Resolver/NativeHashes.g.cs", None),
)
BEGIN = "// BEGIN ALLBLUE NATIVE HASHES"
END = "// END ALLBLUE NATIVE HASHES"


def read_pins(manifest):
    version = manifest["version"]
    if manifest["schema_version"] != 1 or not VERSION.fullmatch(version):
        raise ValueError("Unsupported manifest schema or version")
    rows = []
    for pkg, package in manifest_targets(manifest).items():
        for target, entry in package["targets"].items():
            asset, digest = entry["asset"], entry["sha256"]
            if asset != asset_name(pkg, version, target) or not re.fullmatch("[0-9a-f]{64}", digest) or digest == "0"*64:
                raise ValueError(f"Invalid asset or SHA-256 for {pkg}/{target}")
            rows.append((asset, digest, pkg, target))
    return sorted(rows)


def marker_block(path, lines, template):
    text = path.read_bytes().decode() if path.exists() else template
    pattern = rf"(?m)^([ \t]*){BEGIN}[ \t]*\r?\n[\s\S]*?^[ \t]*{END}[ \t]*(?=\r?$)"
    match = re.search(pattern, text)
    if not match or text.count(BEGIN) != 1 or text.count(END) != 1:
        raise ValueError(f"{path} requires exactly one {BEGIN} / {END} marker pair")
    newline = "\r\n" if "\r\n" in match[0] else "\n"
    section = newline.join(match[1] + line for line in [BEGIN, *lines, END])
    return text[:match.start()] + section + text[match.end():]


def render(path, rows, base):
    suffix = path.suffix
    pairs = [(a, h) for a, h, _, _ in rows]
    if suffix == ".zon":
        # Zig's package-manager fingerprint is not the SHA-256 of a release archive.
        # Keep raw pins as metadata for the SDK's native resolver.
        lines = [f'.@"{a}" = "{h}",' for a, h in pairs]
        template = ('.{\n    .name = .allblue,\n    .version = "0.0.0",\n    .paths = .{"."},\n'
                    f'    .allblue_native_hashes = .{{\n        {BEGIN}\n        {END}\n    }},\n}}\n')
        return marker_block(path, lines, template)
    if suffix == ".swift":
        url = urlsplit(base)
        if url.scheme not in ("http", "https") or not url.netloc or re.search(r'[\s"\\\x00-\x1f]', base):
            raise ValueError("Invalid binary target base URL")
        lines = []
        for asset, digest, pkg, target in rows:
            if name := SWIFT_BINARIES.get((pkg, target)):
                lines.append(f'.binaryTarget(name: "{name}", url: "{base}/{asset}", checksum: "{digest}"),')
        template = ('// swift-tools-version: 5.9\nimport PackageDescription\n\n'
                    'let package = Package(name: "ALLBlue", targets: [\n'
                    f'    {BEGIN}\n    {END}\n])\n')
        return marker_block(path, lines, template)
    if suffix == ".cmake":
        lines = [f'set(ALLBLUE_HASH_{re.sub("[^A-Za-z0-9]", "_", a)} "SHA256={h}")' for a, h in pairs]
    elif suffix == ".properties":
        lines = [f"{a}={h}" for a, h in pairs]
    elif suffix == ".props":
        lines = ["<Project>", "  <ItemGroup>",
                 *(f'    <NativeArtifactHash Include="{a}" Sha256="{h}" />' for a, h in pairs),
                 "  </ItemGroup>", "</Project>"]
    elif suffix == ".cs":
        lines = ["namespace ALLBlue.Resolver;", "", "internal static class NativeHashes", "{",
                 "    internal static readonly System.Collections.Generic.IReadOnlyDictionary<string, string> Pins =",
                 "        new System.Collections.Generic.Dictionary<string, string>", "        {",
                 *(f'            ["{a}"] = "{h}",' for a, h in pairs), "        };", "}"]
    elif suffix == ".dart":
        lines = ["const nativeHashes = <String, String>{", *(f"  '{a}': '{h}'," for a, h in pairs), "};"]
    else:
        start, end = {
            ".py": ("NATIVE_HASHES = {", "}"),
            ".ts": ("export const nativeHashes = {", "} as const;"),
            ".go": ("package nativefetch\n\nvar NativeHashes = map[string]string{", "}"),
        }[suffix]
        indent = "\t" if suffix == ".go" else "    "
        lines = [start, *(f'{indent}"{a}": "{h}",' for a, h in pairs), end]
    return "\n".join(lines) + "\n"


def synchronize(args):
    manifest = json.loads(args.manifest.read_bytes())
    rows = read_pins(manifest)
    updates = {}
    for owner, name, pkg in OUTPUTS:
        path = args.repo_root / name
        if not (args.create_missing or (owner and (args.repo_root / owner).is_dir()) or path.is_file()):
            continue
        if path.suffix == ".swift":
            selected = rows
        elif pkg == "allblue-ohos":
            selected = [row for row in rows if row[2] == "allblue" and row[3] in OHOS_ARCHIVE_TARGETS]
        elif path.suffix == ".dart" and pkg == "allblue":
            selected = [row for row in rows if row[2] != "allblue-hid" and row[3] not in OHOS_SUFFIXES]
        else:
            selected = [row for row in rows if row[2] in PACKAGES
                        and row[3] in SUFFIXES and (pkg is None or row[2] == pkg)]
        result = render(path, selected, manifest["base_download_url"].rstrip("/")).encode()
        if path.suffix not in (".swift", ".zon") and len(result.splitlines()) >= 120:
            raise ValueError(f"Generated hash file too long: {path}")
        if not path.exists() or path.read_bytes() != result:
            updates[path] = result
    for path, result in updates.items():
        if args.check:
            print(f"Hash pin drift: {path}", file=sys.stderr)
        else:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(result)
    return int(args.check and bool(updates))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", type=Path, required=True)
    parser.add_argument("--repo-root", type=Path, default=ROOT)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--create-missing", action="store_true")
    try:
        return synchronize(parser.parse_args())
    except (OSError, KeyError, TypeError, ValueError) as exc:
        parser.exit(1, f"{exc}\n")


if __name__ == "__main__":
    raise SystemExit(main())
