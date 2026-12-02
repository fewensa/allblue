"""Link the transcript executable to the public Zig modules and the shared peer."""
import os
import subprocess
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
repo = here.parents[3]
lib = os.environ["ALLBLUE_LIB_DIR"]
include = ["-I", repo / "c/include"]
subprocess.run(["zig", "build-exe", "-lc", "-L", lib, "-rpath", lib, "-lcontract_peer",
                "-lcontract_profile", "-lallblue", "-lallblue_hid", "--dep", "allblue",
                "--dep", "hid", *include, "-I", here.parent.parent / "peer",
                f"-Mroot={here / 'runner.zig'}", *include, f"-Mallblue={repo / 'zig/src/root.zig'}",
                *include, f"-Mhid={repo / 'zig/src/hid/root.zig'}",
                f"-femit-bin={Path(sys.argv[1]) / 'zig'}"], check=True)
