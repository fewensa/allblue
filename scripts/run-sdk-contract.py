#!/usr/bin/env python3
"""Build an SDK contract lane and verify all of its assertion receipts."""
import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CONTRACT = ROOT / "tests/sdk-contract"
LANES = {
    "rust": ("rust-sync", "rust-async"),
    "c_cpp": ("c11", "cpp17-raii", "cpp17-nothrow"),
    "go": ("go",),
    "python": ("python-sync", "python-async"),
    "zig": ("zig",),
    "dart": ("dart-vm", "dart-web"),
    "ts": ("ts-node", "ts-web", "ts-miniapp"),
    "jvm": ("jvm-java", "jvm-kotlin"),
    "dotnet": ("dotnet",),
    "swift": ("swift",),
}
# Keep the local multi-runtime lanes and let CI select individual runtimes.
SELECTORS = {**LANES, "ts_node": ("ts-node",)}
SELECTORS.update({mode: (mode,) for modes in LANES.values() for mode in modes})
WEB_MODES = {"dart-web", "ts-web", "ts-miniapp"}
MANAGED_LANES = {"dart", "ts", "jvm", "dotnet", "swift"}


def required(manifest, capabilities):
    return {case: item["expected_assertions"] for case, item in manifest.items()
            if item["requires_capability"] is None or capabilities[item["requires_capability"]]}


def verify(mode, expected, output):
    seen = set()
    for line in output.splitlines():
        if not line.startswith("CONTRACT_"):
            continue
        match = re.fullmatch(r"CONTRACT_PASS ([\w-]+) (\w+) ([0-9]+)", line)
        if not match:
            raise ValueError(f"{mode}: malformed receipt {line!r}")
        runner, case, count = match.groups()
        if runner != mode or case in seen or int(count) == 0 or expected.get(case) != int(count):
            raise ValueError(f"{mode}: unexpected receipt {line!r}, expected count {expected.get(case)}")
        seen.add(case)
    if not expected:
        raise ValueError(f"{mode}: no required cases")
    if seen != expected.keys():
        raise ValueError(f"{mode}: missing {', '.join(sorted(expected.keys() - seen))}")


def build_sdk_libraries(directory, env, target, suffix):
    """Build local SDKs outside the checkout when release artifacts are unavailable."""
    workspace = directory / "peer-workspace"
    workspace.mkdir()
    shutil.copy2(ROOT / "rust/Cargo.toml", workspace)
    (workspace / "crates").symlink_to(ROOT / "rust/crates", target_is_directory=True)
    cargo = ["cargo", "build", "--jobs", "4", "--target-dir", target, "--manifest-path"]
    built = subprocess.run([*cargo, workspace / "Cargo.toml", "--no-default-features",
                            "--message-format=json-render-diagnostics", "-p", "allblue-ffi",
                            "-p", "allblue-hid-ffi"], env=env, stdout=subprocess.PIPE, text=True, check=True)
    libraries = {}
    # The SDKs link by public name. Use Cargo's actual cdylib path for this checkout.
    for line in built.stdout.splitlines():
        artifact = json.loads(line)
        if artifact["reason"] == "compiler-artifact" and "cdylib" in artifact["target"]["crate_types"]:
            for filename in map(Path, artifact["filenames"]):
                if filename.suffix == suffix:
                    libraries[filename.stem.removesuffix("_ffi") + suffix] = filename
    return libraries


def build_peer(directory, env, managed):
    target = Path(env.get("CARGO_TARGET_DIR", directory / "target")).resolve()
    lib = directory / "lib"
    lib.mkdir()
    suffix = ".dylib" if sys.platform == "darwin" else ".so"
    names = [name + suffix for name in ("liballblue", "liballblue_hid")]
    if "ALLBLUE_LIB_DIR" in env:
        staged = Path(env["ALLBLUE_LIB_DIR"])
        libraries = {name: (staged / name).resolve(strict=True) for name in names}
    else:
        libraries = build_sdk_libraries(directory, env, target, suffix)
    for name in names:
        (lib / name).symlink_to(libraries[name])
    subprocess.run(["cargo", "build", "--jobs", "4", "--target-dir", target, "--manifest-path",
                    CONTRACT / "runners/rust/Cargo.toml", "--lib"], env=env, check=True)
    (lib / f"libcontract_profile{suffix}").symlink_to(target / "debug" / f"libcontract_profile{suffix}")
    adapter = (["-I", CONTRACT / "peer", CONTRACT / "runners/dart/fixture.c",
                "-L", lib, "-lcontract_profile"] if managed else [])
    subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-fPIC", "-shared", "-pthread",
                    "-I", ROOT / "c/include", CONTRACT / "peer/contract_peer.c",
                    *adapter, "-L", lib,
                    "-lallblue", "-lallblue_hid", f"-Wl,-rpath,{lib}",
                    "-o", lib / f"libcontract_peer{suffix}"], env=env, check=True)
    return lib


def run(selectors, directory):
    selected = {mode for selector in selectors for mode in SELECTORS[selector]}
    subprocess.run([sys.executable, ROOT / "scripts/compile-contract-vectors.py",
                    "--output", directory], check=True)
    manifest = json.loads((directory / "manifest.json").read_text())
    capabilities = json.loads((CONTRACT / "surface-schema.json").read_text())["capabilities"]
    transcript = (directory / "contract.vec").read_text().split("END_CASE\n")[:-1]
    env = dict(os.environ, CARGO_BUILD_JOBS="4")
    if selected - WEB_MODES - set(LANES["rust"]):
        managed = any(selected.intersection(LANES[lane]) - WEB_MODES for lane in MANAGED_LANES)
        lib = build_peer(directory, env, managed)
        env["ALLBLUE_LIB_DIR"] = str(lib)
        env["PYTHONPATH"] = os.pathsep.join(map(str, (ROOT / "python/allblue/src",
                                                     ROOT / "python/allblue-hid/src")))
    for lane, lane_modes in LANES.items():
        modes = [mode for mode in lane_modes if mode in selected]
        if not modes:
            continue
        build = CONTRACT / "runners" / lane / "build.py"
        if lane != "python":
            subprocess.run([sys.executable, build, directory, *modes], env=env, check=True)
        for mode in modes:
            expected = required(manifest, capabilities[mode])
            path = directory / f"{mode}.vec"
            path.write_text("".join(block + "END_CASE\n" for block in transcript
                                    if block.split(maxsplit=2)[1] in expected))
            binary = directory / ("rust-contract" if lane == "rust" else mode)
            command = [sys.executable, build.with_name("runner.py")] if lane == "python" else [binary]
            result = subprocess.run([*command, mode, path], stdout=subprocess.PIPE,
                                    text=True, timeout=90, env=env)
            print(result.stdout, end="", flush=True)
            result.check_returncode()
            verify(mode, expected, result.stdout)
            print(f"CONTRACT_SUMMARY {mode}: {len(expected)} cases passed, {sum(expected.values())} assertions",
                  flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lane", action="append", choices=SELECTORS)
    parser.add_argument("--strict", action="store_true", help="Require exact receipts (always enforced).")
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
