"""Cross-build Node-API v8 addons with official Node headers and architecture-matched import libraries."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
from urllib.request import urlopen


def build(root):
    version = "v22.14.0"
    base = f"https://nodejs.org/dist/{version}/"
    with urlopen(base + "SHASUMS256.txt", timeout=60) as response:
        sums = dict(line.split()[::-1] for line in response.read().decode().splitlines())

    def download(name):
        with urlopen(base + name, timeout=60) as response:
            data = response.read()
        if hashlib.sha256(data).hexdigest() != sums[name]:
            raise ValueError(f"Node distribution checksum mismatch: {name}")
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        return path

    with tarfile.open(download(f"node-{version}-headers.tar.gz")) as archive:
        archive.extractall(root, filter="data")
    env = dict(os.environ, NODE_INCLUDE_DIR=str(root / f"node-{version}/include/node"))
    for arch, cpu in (("x64", "x86_64"), ("arm64", "aarch64")):
        if sys.platform == "win32":
            library = download(f"win-{arch}/node.lib")
            options = ["-A", arch.upper() if arch == "arm64" else arch, f"-DNODE_LIBRARY={library}"]
        elif sys.platform == "darwin":
            options = ["-DCMAKE_OSX_ARCHITECTURES=" + ("arm64" if arch == "arm64" else cpu),
                       "-DCMAKE_OSX_DEPLOYMENT_TARGET=11.0"]
        else:
            options = ["-DCMAKE_C_COMPILER=zig", "-DCMAKE_C_COMPILER_ARG1=cc",
                       f"-DCMAKE_C_FLAGS=-target {cpu}-linux-gnu.2.17", "-DCMAKE_SYSTEM_NAME=Linux"]
        platform = f"{sys.platform}-{arch}"
        for pkg, filename in (("node", "allblue_node.node"), ("hid", "allblue_hid_node.node")):
            source = Path("ts/packages") / pkg
            script = 'import {buildNative} from "../../scripts/native-build.mjs"; buildNative(process.argv[1], process.argv[2], process.argv.slice(3));'
            subprocess.run(["node", "--input-type=module", "-e", script, pkg,
                            str(root / platform / pkg), *options], cwd=source, env=env, check=True)
            out = Path("node-prebuilds") / pkg / platform
            out.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source / "build" / filename, out / filename)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        build(Path(tmp))
