#!/usr/bin/env python3
"""Align source registry package versions with the Cargo workspace version."""
import argparse
import json
from pathlib import Path
import re
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts/release"))
from catalog import CRATES, DART, NPM


def manifests(root):
    version = tomllib.loads((root / "rust/Cargo.toml").read_text())["workspace"]["package"]["version"]
    for wave in CRATES:
        for name in wave:
            path = root / "rust/crates" / name / "Cargo.toml"
            text = path.read_text()
            package = tomllib.loads(text)["package"]
            if package["name"] != name or package["version"] != {"workspace": True}:
                raise ValueError(f"{name} must inherit its workspace version")
            yield path, re.sub(r'(?m)^(allblue[\w-]*\s*=\s*\{[^}\n]*?\bversion\s*=\s*")[^"]+',
                               lambda m: m[1] + version, text)
    for wave in DART:
        for name in wave:
            path = root / "dart/packages" / name / "pubspec.yaml"
            text = path.read_text()
            if f"name: {name}" not in text.splitlines() or not re.search(r"^version: \S+", text, re.M):
                raise ValueError(f"Invalid Dart manifest: {path}")
            yield path, re.sub(r"(?m)^(version: |  allblue[\w_]*: \^)[\d.]+$",
                               lambda m: m[1] + version, text)
    for folder, name in NPM.items():
        path = root / "ts/packages" / folder / "package.json"
        doc = json.loads(path.read_text())
        if doc["name"] != name:
            raise ValueError(f"Expected {name} in {path}")
        original = doc["version"]
        doc["version"] = version
        yield path, path.read_text() if original == version else json.dumps(doc, indent=2) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="Report mismatches without updating files")
    args = parser.parse_args()
    changes = [(path, content) for path, content in manifests(ROOT) if path.read_text() != content]
    for path, content in changes:
        print(path.relative_to(ROOT))
        if not args.check:
            path.write_text(content)
    return bool(changes) and args.check


if __name__ == "__main__":
    sys.exit(main())
