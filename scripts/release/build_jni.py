"""Build both desktop JNI architectures on each release host."""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def build(out):
    source = Path("jvm/allblue-jni/src/main/native").resolve()
    for arm in (False, True):
        arch = "aarch64" if arm else "amd64"
        if sys.platform == "win32":
            target = "windows-" + arch
            filename = "allblue_jni.dll"
            options = ["-A", "ARM64" if arm else "x64", "-DCMAKE_C_FLAGS=/experimental:c11atomics"]
        elif sys.platform == "darwin":
            target = "macos-" + ("aarch64" if arm else "x86_64")
            filename = "liballblue_jni.dylib"
            options = ["-DCMAKE_OSX_ARCHITECTURES=" + ("arm64" if arm else "x86_64"),
                       "-DCMAKE_OSX_DEPLOYMENT_TARGET=11.0"]
        elif sys.platform == "linux":
            target = "linux-" + arch
            filename = "liballblue_jni.so"
            cpu = "aarch64" if arm else "x86_64"
            options = ["-DCMAKE_C_COMPILER=zig", "-DCMAKE_C_COMPILER_ARG1=cc",
                       f"-DCMAKE_C_FLAGS=-target {cpu}-linux-gnu.2.17", "-DCMAKE_SYSTEM_NAME=Linux"]
        else:
            raise ValueError(f"Unknown desktop platform: {sys.platform}")
        with tempfile.TemporaryDirectory() as temp:
            build_dir = Path(temp) / "build"
            output = Path(temp) / "lib"
            subprocess.run(["cmake", "-S", source, "-B", build_dir, "-DCMAKE_BUILD_TYPE=Release",
                            f"-DBRIDGE_OUTPUT={output}", *options], check=True)
            subprocess.run(["cmake", "--build", build_dir, "--config", "Release", "--parallel", "4"], check=True)
            dest = out / "io/allblue/jni" / target
            dest.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(output / filename, dest / filename)


if __name__ == "__main__":
    build(Path("jni-resources"))
