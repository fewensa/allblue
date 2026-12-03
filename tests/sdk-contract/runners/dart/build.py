"""Compile the browser interpreter and resolve native SDKs against local libraries."""
import json
import os
import shlex
import subprocess
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
repo = here.parents[3]
out = Path(sys.argv[1])
dart = repo / "dart"
# Resolve the local packages in the build directory so an SDK checkout never
# acquires a pubspec.lock merely from running the contract lane.
project = out / "dart-project"
project.mkdir()
dependencies = {name: {"path": str(dart / "packages" / name)}
                for name in ("allblue_ble", "allblue_core", "allblue_hid")}
(project / "pubspec.yaml").write_text(json.dumps({
    "name": "sdk_contract", "environment": {"sdk": "^3.6.0"},
    "dependencies": {"async": "^2.11.0", "ffi": "^2.1.3", **dependencies},
    "dependency_overrides": {"allblue_core": dependencies["allblue_core"]},
}))
subprocess.run(["dart", "pub", "get"], cwd=project, check=True)
packages = "--packages=" + str(project / ".dart_tool/package_config.json")
compiled = out / "browser.js"
if "dart-web" in sys.argv[2:]:
    subprocess.run(["dart", "compile", "js", packages, here / "web.dart", "-o", compiled], check=True)
wasm = os.getenv("ALLBLUE_WASM", dart / "packages/allblue/lib/wasm/allblue_wasm.wasm")
# Running the VM entry point as a package activates the SDK's packet and DNS native asset hooks.
if "dart-vm" in sys.argv[2:]:
    for source in ("runner.dart", "native.dart"):
        (project / source).write_bytes((here / source).read_bytes())
for name, command, suffix in [
        ("dart-vm", ["dart", "run", "native.dart"], []),
        ("dart-web", ["node", here / "web.mjs", compiled], [wasm])]:
    if name not in sys.argv[2:]:
        continue
    path = out / name
    cwd = "cd " + shlex.quote(str(project)) + "\n" if name == "dart-vm" else ""
    path.write_text("#!/bin/sh\n" + cwd + "exec " + shlex.join(map(str, command)) + ' "$@" '
                    + shlex.join(map(str, suffix)) + "\n")
    path.chmod(0o755)
