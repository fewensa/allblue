"""Assemble AAR variants from the original Android SDK and compiled Rust slices."""
from copy import copy
from pathlib import Path
import re
import subprocess
import sys
import zipfile

from catalog import ANDROID_ABIS, asset_name
from inspect_packages import android_payload, exact


def exports(nm, library):
    lines = subprocess.check_output(
        [nm, "--dynamic", "--defined-only", "--extern-only", "--format=just-symbols", library],
        text=True,
    )
    return sorted(name for name in lines.splitlines() if name.startswith(("allblue_", "Java_", "JNI_")))


def verify_exports(root, llvm):
    header = Path(__file__).resolve().parents[2] / "c/include/allblue/allblue.h"
    source = subprocess.check_output(["cc", "-E", "-P", "-x", "c", "-D__ANDROID__", header], text=True)
    public = set(re.findall(r"\b(allblue_[a-zA-Z0-9_]+)\s*\((?!\s*\*)", source))
    for abi in ANDROID_ABIS["android-universal"]:
        baseline = exports(llvm / "llvm-nm", root / "full" / abi / "liballblue.so")
        if missing := public - set(baseline):
            raise ValueError(f"{abi} missing C ABI exports: {sorted(missing)}")
        for profile in ("wireless", "bluetooth", "net"):
            library = root / profile / abi / "liballblue.so"
            exact(exports(llvm / "llvm-nm", library), baseline, f"{profile}/{abi} C and Android JNI exports")


def stage(dist, version, root, llvm):
    full = dist / asset_name("allblue", version, "android-universal")
    with zipfile.ZipFile(full) as base:
        android_payload(base, "allblue")
        for profile in ("full", "wireless", "bluetooth", "net"):
            package = "allblue" if profile == "full" else f"allblue-{profile}"
            for target, abis in ANDROID_ABIS.items():
                if package == "allblue" and target == "android-universal":
                    continue
                path = dist / asset_name(package, version, target)
                with zipfile.ZipFile(path, "w") as archive:
                    for member in base.infolist():
                        name = member.filename
                        if name.startswith("jni/") and name.split("/")[1] not in abis:
                            continue
                        data = base.read(member)
                        if profile != "full" and name.endswith("/liballblue.so"):
                            library = root / profile / name.split("/")[1] / "liballblue.so"
                            data = library.read_bytes()
                        archive.writestr(copy(member), data)
                with zipfile.ZipFile(path) as archive:
                    android_payload(archive, package, target)
    verify_exports(root, llvm)


if __name__ == "__main__":
    version, root, llvm = sys.argv[1:]
    stage(Path("dist"), version, Path(root), Path(llvm))
