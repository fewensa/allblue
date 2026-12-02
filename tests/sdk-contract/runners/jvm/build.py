"""Compile Java 8 bytecode, the Kotlin facade client and a fixture-only JNI bridge."""
import os
import shlex
import shutil
import subprocess
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
repo = here.parents[3]
jvm = repo / "jvm"
out = Path(sys.argv[1])
lib = Path(os.environ["ALLBLUE_LIB_DIR"])
java = Path(os.getenv("JAVA_HOME") or Path(shutil.which("javac")).resolve().parents[1])
platform = "darwin" if sys.platform == "darwin" else "linux"
suffix = ".dylib" if platform == "darwin" else ".so"
bridge = out / ("libcontract_jni" + suffix)
subprocess.run(["cc", "-shared", "-fPIC", "-std=c11", "-Wall", "-Wextra", "-Werror",
                "-I", java / "include", "-I", java / "include" / platform,
                "-I", repo / "c/include", "-I", here.parent.parent / "peer",
                "-I", jvm / "allblue-jni/src/main/native", here / "peer.c", "-L", lib,
                "-lcontract_peer", f"-Wl,-rpath,{lib}", "-o", bridge], check=True)
subprocess.run([jvm / "gradlew", "--max-workers=4", "--no-daemon", "-PallbluePublishing",
                "-p", here, "installDist"], check=True)
classpath = str(here / "build/install/sdk-contract-jvm/lib/*")
command = ["java", "-Dcontract.bridge=" + str(bridge), "-cp", classpath, "contract.Runner"]
for mode in ("jvm-java", "jvm-kotlin"):
    path = out / mode
    path.write_text("#!/bin/sh\nexec " + shlex.join(command) + ' "$@"\n')
    path.chmod(0o755)
