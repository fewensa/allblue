"""Build the real shared libraries and three public-header reference modes."""
import os
import shutil
import subprocess
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
repo = here.parents[3]
out = Path(sys.argv[1])
# An isolated workspace copy keeps cargo metadata and the lockfile out of rust/.
workspace = out / "rust"
workspace.mkdir()
shutil.copy2(repo / "rust/Cargo.toml", workspace)
(workspace / "crates").symlink_to(repo / "rust/crates", target_is_directory=True)
target = Path(os.environ.get("CARGO_TARGET_DIR", out / "target")).resolve()
subprocess.run(["cargo", "build", "--jobs", "4", "--no-default-features",
                "--manifest-path", workspace / "Cargo.toml", "--target-dir", target,
                "-p", "allblue-ffi", "-p", "allblue-hid-ffi"], check=True)
subprocess.run(["cargo", "build", "--jobs", "4", "--lib", "--manifest-path",
                here.parent / "rust/Cargo.toml", "--target-dir", target], check=True)
flags = ["-Wall", "-Wextra", "-Werror", "-pthread", "-I", repo / "c/include"]
common = []
for source in (here / "../../peer/contract_peer.c", here / "transcript.c"):
    obj = out / (source.stem + ".o")
    subprocess.run(["cc", "-std=c11", *flags, "-c", source, "-o", obj], check=True)
    common.append(obj)
libs = target / "debug"
for mode in ("c11", "cpp17-raii", "cpp17-nothrow"):
    compiler = ["cc", "-std=c11"] if mode == "c11" else ["c++", "-std=c++17"]
    if mode == "cpp17-nothrow":
        compiler.append("-fno-exceptions")
    src = here / ("c11.c" if mode == "c11" else "cpp17.cpp")
    subprocess.run([*compiler, *flags, src, *common, "-L", libs, f"-Wl,-rpath,{libs}",
                    "-lcontract_profile", "-lallblue_ffi", "-lallblue_hid_ffi", "-o", out / mode], check=True)
