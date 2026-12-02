#!/usr/bin/env python3
"""Build a reference lane and verify all of its assertion receipts."""
import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CONTRACT = ROOT / "tests/sdk-contract"
LANES = {"rust": ("rust-sync", "rust-async"), "c_cpp": ("c11", "cpp17-raii", "cpp17-nothrow")}


def required(manifest, capabilities):
    return {case: item["expected_assertions"] for case, item in manifest.items()
            if item["requires_capability"] is None or capabilities[item["requires_capability"]]}


def verify(mode, expected, output):
    seen = set()
    for line in output.splitlines():
        if not line.startswith("CONTRACT_PASS"):
            continue
        match = re.fullmatch(r"CONTRACT_PASS ([\w-]+) (\w+) ([0-9]+)", line)
        if not match:
            raise ValueError(f"{mode}: malformed receipt {line!r}")
        runner, case, count = match.groups()
        if runner != mode or case in seen or expected.get(case) != int(count):
            raise ValueError(f"{mode}: unexpected receipt {line!r}, expected count {expected.get(case)}")
        seen.add(case)
    if seen != expected.keys():
        raise ValueError(f"{mode}: missing {', '.join(sorted(expected.keys() - seen))}")


def run(lanes, directory):
    subprocess.run([sys.executable, ROOT / "scripts/compile-contract-vectors.py",
                    "--output", directory], check=True)
    manifest = json.loads((directory / "manifest.json").read_text())
    capabilities = json.loads((CONTRACT / "surface-schema.json").read_text())["capabilities"]
    transcript = (directory / "contract.vec").read_text().split("END_CASE\n")[:-1]
    env = dict(os.environ, CARGO_BUILD_JOBS="4")
    for lane in lanes:
        build = CONTRACT / "runners" / lane / "build.py"
        subprocess.run([sys.executable, build, directory], env=env, check=True)
        for mode in LANES[lane]:
            expected = required(manifest, capabilities[mode])
            path = directory / f"{mode}.vec"
            path.write_text("".join(block + "END_CASE\n" for block in transcript
                                    if block.split(maxsplit=2)[1] in expected))
            binary = directory / ("rust-contract" if lane == "rust" else mode)
            result = subprocess.run([binary, mode, path], stdout=subprocess.PIPE,
                                    text=True, timeout=90, env=env)
            print(result.stdout, end="", flush=True)
            result.check_returncode()
            verify(mode, expected, result.stdout)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lane", action="append", choices=LANES)
    parser.add_argument("--list", action="store_true")
    args = parser.parse_args()
    if args.list:
        for lane, modes in LANES.items():
            print(lane, *modes)
    else:
        with tempfile.TemporaryDirectory(prefix="allblue-contract-") as directory:
            try:
                run(dict.fromkeys(args.lane or LANES), Path(directory))
            except (ValueError, OSError, subprocess.SubprocessError) as exc:
                parser.exit(1, f"SDK contract failed: {exc}\n")
