"""Run public .NET and Zig custom drivers against this CI run's desktop archives."""
import os
from pathlib import Path
import subprocess
import sys
from xml.etree import ElementTree


def main():
    windows = sys.platform == "win32"
    suffix = "windows-x86_64.zip" if windows else "macos-universal.tar.gz"
    native = Path("native").resolve()
    native.mkdir()
    for package in ("allblue", "allblue-hid"):
        archive, = Path("dist").glob(f"{package}-v*-{suffix}")
        subprocess.run(["cmake", "-E", "tar", "xf", archive.resolve()], cwd=native, check=True)

    libdir = native / ("bin" if windows else "lib")
    env = dict(os.environ, ALLBLUE_LIB_DIR=str(libdir))
    if windows:
        env["PATH"] = str(libdir) + os.pathsep + env["PATH"]
    macos_linkage = []
    if sys.platform == "darwin":
        sdk = subprocess.check_output(["xcrun", "--sdk", "macosx", "--show-sdk-path"], text=True).strip()
        machine = os.uname().machine
        arch = "aarch64" if machine == "arm64" else machine
        # An explicit host target uses Zig 0.14.1's bundled libSystem stub. The
        # macOS 26.5 SDK advertises arm64e, which Zig does not match to arm64.
        macos_linkage = ["-target", f"{arch}-macos", "--sysroot", sdk]

    for suite, assembly, test_filter, module, zig_test, zig_root in (
        ("channel", "ALLBlue.Tests", "CustomEndpointTests", "allblue", "custom", "root"),
        ("hid", "ALLBlue.Hid.Tests", "HidWriteReportTests", "allblue_hid", "allblue_hid", "hid/root"),
    ):
        subprocess.run(["dotnet", "test", f"dotnet/tests/{assembly}", "-m:1",
                        "--filter", f"FullyQualifiedName~{test_filter}",
                        "--logger", f"trx;LogFileName={suite}.trx", "--results-directory", "results"],
                       env=env, check=True)
        counters = ElementTree.parse(f"results/{suite}.trx").find(".//{*}Counters")
        passed = int(counters.attrib["passed"])
        if not passed or passed != int(counters.attrib["total"]):
            raise RuntimeError(f"Incomplete {suite} test receipt: {counters.attrib}")
        print(f"Passed all {passed} .NET {suite} cases.", flush=True)

        if windows:
            linkage = ["-target", "x86_64-windows-msvc", str(native / "lib" / f"{module}.dll.lib")]
        elif macos_linkage:
            # Zig rebases absolute -L paths under the sysroot.
            linkage = [*macos_linkage, str(libdir / f"lib{module}.dylib"), "-rpath", str(libdir)]
        else:
            linkage = [f"-L{libdir}", f"-l{module}", "-rpath", str(libdir)]
        subprocess.run(["zig", "test", "-lc", "-j2", *linkage, "--dep", module,
                        f"-Mroot=zig/tests/{zig_test}.zig", "-I", str(native / "include"),
                        f"-M{module}=zig/src/{zig_root}.zig"], env=env, check=True)


if __name__ == "__main__":
    main()
