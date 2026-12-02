"""Build registry distributions from verified release archives and platform addons."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from inspect_packages import npm_tarball
from catalog import ADDONS, DESKTOP, NPM, NUGET, PACKAGES, PLATFORMS, member, metadata, require


def run(*args, **kwargs):
    subprocess.run(args, check=True, **kwargs)


def stage_native(pkg, version, out, wheel):
    source = Path("python") / pkg if wheel else Path("dotnet/src") / NUGET[pkg]
    build = [sys.executable, "-m", "build", "--no-isolation", "--outdir", out, source]
    if wheel:
        run(*build, "--sdist")
    for target, (tag, rid) in DESKTOP.items():
        name, data = member(Path("dist"), pkg, version, target)
        with tempfile.TemporaryDirectory() as temp:
            directory = Path(temp) if wheel else source / "runtimes" / rid / "native"
            directory.mkdir(parents=True, exist_ok=True)
            (directory / name).write_bytes(data)
            if wheel:
                run(*build, "--wheel", env=dict(os.environ, ALLBLUE_WHEEL_TAG=tag,
                    ALLBLUE_LIB_DIR=str(directory), ALLBLUE_LIB_FILENAME=name))
    if wheel:
        run(sys.executable, "-m", "twine", "check", "--strict", *sorted(out.iterdir()))
    else:
        run("dotnet", "pack", source, "-c", "Release", "-o", out)


def rewrite_manifest(source, version):
    doc = json.loads(source.read_text())
    require(doc["version"] == version, f"Unexpected version in {source}")
    for key in ("dependencies", "devDependencies", "optionalDependencies", "peerDependencies"):
        for name, spec in doc.get(key, {}).items():
            if spec == "workspace:*" and name in NPM.values():
                doc[key][name] = version
    result = json.dumps(doc, indent=2) + "\n"
    require("workspace:*" not in result, f"Unresolved workspace dependency in {source}")
    return result


def pack_npm(version, dry, out):
    npm_version = subprocess.check_output(["npm", "--version"], text=True).strip()
    require(tuple(map(int, npm_version.split("."))) >= (11, 5, 1), "npm >= 11.5.1 required")
    for pkg, name in NPM.items():
        source = Path("ts/packages") / pkg
        with tempfile.TemporaryDirectory() as tmp:
            stage = Path(tmp)
            (stage / "package.json").write_text(rewrite_manifest(source / "package.json", version))
            shutil.copyfile(source / "README.md", stage / "README.md")
            shutil.copyfile("LICENSE", stage / "LICENSE")
            shutil.copytree(source / "build", stage / "build", ignore=shutil.ignore_patterns("*.node", "native"))
            if pkg in ADDONS:
                (stage / "scripts").mkdir()
                shutil.copyfile(source / "scripts/install.cjs", stage / "scripts/install.cjs")
                for platform in PLATFORMS:
                    path = Path(platform) / ADDONS[pkg]
                    dest = stage / "prebuilds" / path
                    dest.parent.mkdir(parents=True)
                    shutil.copyfile(Path("node-prebuilds") / pkg / path, dest)
            if pkg == "web":
                file, data = member(Path("dist"), "allblue", version, "wasm32")
                (stage / "build" / file).write_bytes(data)
            if dry:
                run("npm", "pack", "--dry-run", cwd=stage)
            output = subprocess.check_output(["npm", "pack", "--json", "--pack-destination", out], cwd=stage)
            tarball = out / json.loads(output)[0]["filename"]
            if pkg in ("net", "allblue"):
                npm_tarball(tarball, name, version, Path("dist"))
            if not dry and not metadata("npm", name, version):
                run("npm", "publish", tarball, "--provenance", "--access", "public", cwd=stage)


if __name__ == "__main__":
    registry = sys.argv[1]
    version = os.environ["VERSION"]
    out = Path("packages").resolve()
    out.mkdir(exist_ok=True)
    if registry == "npm":
        pack_npm(version, os.environ["DRY_RUN"] == "true", out)
    elif registry == "nuget":
        for pkg in PACKAGES:
            stage_native(pkg, version, out, False)
    else:
        stage_native(sys.argv[2], version, out, True)
