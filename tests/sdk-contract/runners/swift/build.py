"""Compile the two source overlays with testable visibility and strict concurrency."""
import os
import subprocess
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
src = here.parents[3] / "swift/Sources"
out = Path(sys.argv[1])
lib = os.environ["ALLBLUE_LIB_DIR"]
suffix = ".dylib" if sys.platform == "darwin" else ".so"
flags = ["swiftc", "-j", "4", "-strict-concurrency=complete", "-warnings-as-errors",
         "-I", src / "CALLBlue/include", "-I", src / "CALLBlueHid/include", "-L", lib,
         "-Xlinker", "-rpath", "-Xlinker", lib]
for module, native in [("ALLBlue", "allblue"), ("ALLBlueHid", "allblue_hid")]:
    subprocess.run([*flags, "-module-name", module, "-emit-library", "-enable-testing",
                    "-emit-module", "-emit-module-path", out / (module + ".swiftmodule"),
                    *sorted((src / module).glob("*.swift")), "-l" + native,
                    "-o", out / ("libContract" + module + suffix)], check=True)
subprocess.run([*flags, "-parse-as-library", "-I", out, "-L", out, "-I", here / "FixtureABI",
                "-Xlinker", "-rpath", "-Xlinker", out, "-lContractALLBlue", "-lContractALLBlueHid", "-lcontract_peer",
                here / "Runner.swift", "-o", out / "swift"], check=True)
