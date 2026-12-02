"""Compile the transcript runner with the SDK's test-only handle constructors."""
import os
import shlex
import subprocess
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
repo = here.parents[3]
lib = os.environ["ALLBLUE_LIB_DIR"]
env = os.environ.copy()
env["CGO_CFLAGS"] = shlex.join(["-I" + str(repo / "c/include"), "-I" + str(here.parent.parent / "peer"),
                                *shlex.split(env.get("CGO_CFLAGS", ""))])
env["CGO_LDFLAGS"] = shlex.join(["-L" + lib, "-Wl,-rpath," + lib,
                                 *shlex.split(env.get("CGO_LDFLAGS", ""))])
subprocess.run(["go", "build", "-tags", "sdkcontract", "-o", Path(sys.argv[1]) / "go",
                *sorted(here.glob("*.go"))], cwd=repo / "go", env=env, check=True)
