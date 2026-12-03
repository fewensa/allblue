#!/usr/bin/env python3
"""Compile consumers of the frozen ABI and resolve their public symbol references."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def main():
    baseline = json.loads((ROOT / "c/abi-baseline.json").read_text())
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "rust/target")).resolve()
    subprocess.run(["cargo", "build", "--manifest-path", str(ROOT / "rust/Cargo.toml"),
                    "--target-dir", str(target), "--jobs", "2", "--lib", "--no-default-features",
                    "-p", "allblue-ffi", "-p", "allblue-hid-ffi"], check=True)
    with tempfile.TemporaryDirectory() as work:
        for lib, abi in baseline.items():
            for cpp in (False, True):
                compiler = os.environ.get("CXX" if cpp else "CC", "c++" if cpp else "cc")
                assertion = "static_assert" if cpp else "_Static_assert"
                lines = [f"#include <allblue/{lib}.h>"]
                if cpp and lib == "allblue":
                    lines.append("#include <allblue/allblue.hpp>")
                for name, value in abi["constants"].items():
                    lines.append(f'{assertion}({name} == {value}, "{name}");')
                lines.extend(["typedef void (*fn)(void);",
                              "static void use(fn p) { fn volatile slot = p; (void)slot; }",
                              "int main(void) {"])
                lines.extend(f"  use((fn)&{name});" for name in abi["symbols"])
                lines.append("#ifdef __APPLE__")
                lines.extend(f"  use((fn)&{name});" for name in abi["apple_symbols"])
                lines.extend(["#endif", "  return 0; }"])
                source = "\n".join(lines)
                args = [compiler, "-x", "c++" if cpp else "c", "-std=c++17" if cpp else "-std=c11",
                        "-pedantic-errors", "-I", str(ROOT / "c/include"), "-"]
                subprocess.run([*args, "-L", str(target / "debug"), f"-l{lib}", "-o", f"{work}/probe"],
                               input=source, text=True, check=True)
                if abi["apple_symbols"] and sys.platform != "darwin":
                    subprocess.run([*args, "-D__APPLE__", "-fsyntax-only"], input=source,
                                   text=True, check=True)
    print("C11 and C++17 ABI probes passed")


if __name__ == "__main__":
    main()
