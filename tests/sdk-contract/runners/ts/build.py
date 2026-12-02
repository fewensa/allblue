"""Build the SDKs and load the native transport fixture through their public resolvers."""
import os
import shlex
import subprocess
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
repo = here.parents[3]
out = Path(sys.argv[1])
ts = repo / "ts"
subprocess.run(["pnpm", "install", "--frozen-lockfile", "--ignore-scripts"], cwd=ts, check=True)
subprocess.run(["pnpm", "--workspace-concurrency=1", "-r", "build"], cwd=ts, check=True)
lib = Path(os.environ["ALLBLUE_LIB_DIR"])
adapter = out / "node-libs"
adapter.mkdir()
addon = adapter / "contract.node"
include = subprocess.check_output(["node", "-p", "require('path').resolve(process.execPath,'../../include/node')"], text=True).strip()
command = ["cc", "-shared", "-fPIC", "-std=c11", "-Wall", "-Wextra", "-Werror",
           "-I", os.getenv("NODE_INCLUDE_DIR", include), "-I", repo / "c/include", "-I", here.parent.parent / "peer",
           here / "native.c", "-L", lib, "-lcontract_peer", f"-Wl,-rpath,{lib}", "-o", addon]
if sys.platform == "darwin":
    command += ["-undefined", "dynamic_lookup"]
subprocess.run(command, check=True)
suffix = ".dylib" if sys.platform == "darwin" else ".so"
for name in ("allblue", "allblue_hid"):
    (adapter / ("lib" + name + suffix)).symlink_to(addon)
for mode in ("ts-node", "ts-web", "ts-miniapp"):
    path = out / mode
    path.write_text("#!/bin/sh\nexport ALLBLUE_LIB_DIR=" + shlex.quote(str(adapter))
                    + "\nexec node " + shlex.quote(str(here / "runner.mjs")) + ' "$@"\n')
    path.chmod(0o755)
