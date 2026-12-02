"""Build the three public-header reference modes."""
import os
import subprocess
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
repo = here.parents[3]
out = Path(sys.argv[1])
flags = ["-Wall", "-Wextra", "-Werror", "-pthread", "-I", repo / "c/include"]
common = out / "transcript.o"
subprocess.run(["cc", "-std=c11", *flags, "-c", here / "transcript.c", "-o", common], check=True)
libs = os.environ["ALLBLUE_LIB_DIR"]
for mode in ("c11", "cpp17-raii", "cpp17-nothrow"):
    compiler = ["cc", "-std=c11"] if mode == "c11" else ["c++", "-std=c++17"]
    if mode == "cpp17-nothrow":
        compiler.append("-fno-exceptions")
    src = here / ("c11.c" if mode == "c11" else "cpp17.cpp")
    subprocess.run([*compiler, *flags, src, common, "-L", libs, f"-Wl,-rpath,{libs}",
                    "-lcontract_peer", "-lcontract_profile", "-lallblue", "-lallblue_hid", "-o", out / mode], check=True)
