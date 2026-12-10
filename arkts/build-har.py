#!/usr/bin/env python3
"""Build a release HAR with Hvigor from the two published OHOS native layouts."""
import argparse
import io
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile

ARKTS = Path(__file__).resolve().parent
REPO = ARKTS.parent
ABIS = {"arm64-v8a": 183, "x86_64": 62}
LIBRARIES = ("liballblue.so", "liballblue_hid.so", "liballblue_ohos_napi.so")
NAPI_PACKAGE = "liballblue_ohos_napi"
NAPI_PATH = f"src/main/cpp/types/{NAPI_PACKAGE}"
HOST_IMPORT = "../platforms/ohos/src/main/ets/AllblueOhosHost"


def native_inputs(directory):
    inputs = {}
    for abi, machine in ABIS.items():
        for library in LIBRARIES:
            relative = f"libs/{abi}/{library}"
            path = directory / abi / library
            with path.open("rb") as file:
                header = file.read(64)
            if (len(header) != 64 or header[:7] != b"\x7fELF\x02\x01\x01" or
                    struct.unpack_from("<HH", header, 16) != (3, machine)):
                raise ValueError(f"{path}: expected a 64-bit {abi} ELF shared library")
            inputs[relative] = path
    return inputs


def write_hvigor_file(path, task):
    path.write_text(f"import {{ {task} }} from '@ohos/hvigor-ohos-plugin';\n"
                    f"export default {{ system: {task}, plugins: [] }};\n")


def stage_project(staging, inputs, host, napi_types):
    module = staging / "allblue"
    module.mkdir()
    for name in ("oh-package.json5", "index.ets", "index.d.ts"):
        shutil.copyfile(ARKTS / name, module / name)
    shutil.copytree(ARKTS / "src", module / "src")
    shutil.copytree(host, module / "src/main/ets/host")
    shutil.copytree(napi_types, module / NAPI_PATH)
    wrapper = (ARKTS / "Host.ets").read_text().replace(HOST_IMPORT, "./src/main/ets/host/AllblueOhosHost")
    (module / "Host.ets").write_text(wrapper)
    for name, file in inputs.items():
        dest = module / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(file, dest)

    shutil.copyfile(ARKTS / "build-profile.json5", staging / "build-profile.json5")
    (module / "build-profile.json5").write_text(
        '{"apiType":"stageMode","buildOption":{"nativeLib":{"debugSymbol":{"strip":false}}},'
        '"targets":[{"name":"default"}]}\n')
    (staging / "oh-package.json5").write_text('{"modelVersion":"5.0.0","dependencies":{}}\n')
    (staging / "AppScope").mkdir()
    (staging / "AppScope/app.json5").write_text(
        '{"app":{"bundleName":"io.allblue.har","vendor":"ALLBlue","versionCode":1,"versionName":"1.0.0"}}\n')
    (staging / "hvigor").mkdir()
    (staging / "hvigor/hvigor-config.json5").write_text('{"modelVersion":"5.0.0","dependencies":{}}\n')
    write_hvigor_file(staging / "hvigorfile.ts", "appTasks")
    write_hvigor_file(module / "hvigorfile.ts", "harTasks")


def build_declarations(staging, module):
    """Emit declarations for the portable SDK; the host declaration uses AbilityKit directly."""
    source = staging / "declaration-source"
    source.mkdir()
    for path in (ARKTS / "src/main/ets").glob("*.ets"):
        if not path.stem.startswith("Napi"):
            shutil.copyfile(path, source / path.with_suffix(".ts").name)
    subprocess.run(["npm", "exec", "--yes", "--package", "typescript@5.9.3", "--", "tsc", "--strict",
                    "--emitDeclarationOnly", "--declaration", "--target", "ES2022", "--module", "ES2022",
                    "--outDir", module / "types", *sorted(source.glob("*.ts"))], cwd=staging, check=True)


def attach_declarations(source, output, module):
    """Preserve the Hvigor payload and add the public and local native-module declarations."""
    paths = [module / "index.d.ts", *sorted((module / "types").glob("*.d.ts")),
             *sorted((module / NAPI_PATH).glob("*"))]
    files = {f"package/{path.relative_to(module).as_posix()}": path for path in paths if path.is_file()}
    with tarfile.open(source, "r:*") as compiled, tarfile.open(output, "w:gz") as packaged:
        for member in compiled:
            if member.name not in files:
                packaged.addfile(member, compiled.extractfile(member) if member.isfile() else None)
        for name, path in files.items():
            data = path.read_bytes()
            entry = tarfile.TarInfo(name)
            entry.size = len(data)
            packaged.addfile(entry, io.BytesIO(data))


def pack_portable(module, output):
    """Pack a source HAR directly when DevEco Studio / Hvigor is unavailable."""
    excluded = {"build-profile.json5", "hvigorfile.ts"}
    with tarfile.open(output, "w:gz") as packaged:
        for path in sorted(module.rglob("*")):
            if not path.is_file():
                continue
            relative = path.relative_to(module).as_posix()
            if relative in excluded:
                continue
            data = path.read_bytes()
            entry = tarfile.TarInfo(f"package/{relative}")
            entry.size = len(data)
            entry.mode = 0o755 if path.suffix == ".so" else 0o644
            entry.mtime = 0
            packaged.addfile(entry, io.BytesIO(data))


def verify_archive(archive, inputs):
    with tarfile.open(archive, "r:*") as har:
        names = har.getnames()
        for name in ("oh-package.json5", "index.d.ts", "types/Public.d.ts",
                     f"{NAPI_PATH}/oh-package.json5", f"{NAPI_PATH}/index.d.ts", *inputs):
            member = f"package/{name}"
            if names.count(member) != 1 or not har.getmember(member).isfile():
                raise ValueError(f"{archive}: expected one regular file at {member}")
            if name in inputs:
                with har.extractfile(member) as packaged:
                    if packaged.read() != inputs[name].read_bytes():
                        raise ValueError(f"{archive}: {member} differs from its release input")
        expected = {f"package/{name}" for name in inputs}
        libraries = {name for name in names if name.startswith("package/libs/") and name.endswith(".so")}
        if libraries != expected:
            raise ValueError(f"{archive}: unexpected native libraries: {sorted(libraries - expected)}")


def option_path(value):
    return Path(value).expanduser().resolve()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--native-dir", type=option_path, required=True,
                        help="Directory holding arm64-v8a/ and x86_64/ with three .so files each")
    parser.add_argument("--output-dir", type=option_path, required=True)
    parser.add_argument("--hvigor", default=os.environ.get("HVIGOR", "hvigorw"), help="Hvigor executable")
    parser.add_argument("--ohpm", default=os.environ.get("OHPM", "ohpm"), help="OHPM executable for local build inputs")
    parser.add_argument("--portable", action="store_true",
                        help="Assemble a source HAR with TypeScript declarations without Hvigor/OHPM")
    parser.add_argument("--version", help="Override the output archive version")
    parser.add_argument("--napi-types", type=option_path,
                        default=REPO / "platforms/ohos/src/main/cpp/types" / NAPI_PACKAGE,
                        help="Shared #394 native-module declaration package")
    args = parser.parse_args()
    manifest_version = re.search(r'"version"\s*:\s*"([^"]+)"', (ARKTS / "oh-package.json5").read_text())
    version = args.version or (manifest_version[1] if manifest_version else "")
    if not re.fullmatch(r"\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?", version):
        parser.error("arkts/oh-package.json5 has no valid version")
    host = REPO / "platforms/ohos/src/main/ets"
    try:
        inputs = native_inputs(args.native_dir)
        if not (host / "AllblueOhosHost.ets").is_file() or not (args.napi_types / "oh-package.json5").is_file():
            raise ValueError("the shared OHOS host and native declaration package from #394 are required")
        hvigor = None if args.portable else shutil.which(args.hvigor)
        ohpm = None if args.portable else shutil.which(args.ohpm)
        if not args.portable and (hvigor is None or ohpm is None):
            raise ValueError("set --hvigor and --ohpm to installed DevEco Studio build executables")
        with tempfile.TemporaryDirectory(prefix="allblue-har-") as work:
            staging = Path(work)
            stage_project(staging, inputs, host, args.napi_types)
            module = staging / "allblue"
            if args.version:
                oh_pkg = module / "oh-package.json5"
                oh_pkg.write_text(re.sub(r'("version"\s*:\s*")[^"]+"', rf'\g<1>{version}"', oh_pkg.read_text(), count=1))
                napi_pkg = module / NAPI_PATH / "oh-package.json5"
                napi_pkg.write_text(re.sub(r'("version"\s*:\s*")[^"]+"', rf'\g<1>{version}"', napi_pkg.read_text(), count=1))
            build_declarations(staging, module)
            args.output_dir.mkdir(parents=True, exist_ok=True)
            output = args.output_dir / f"allblue-v{version}-ohos-arkts.har"
            with tempfile.NamedTemporaryFile(dir=args.output_dir, suffix=".har.tmp", delete=False) as file:
                temporary = Path(file.name)
            try:
                if args.portable:
                    pack_portable(module, temporary)
                else:
                    subprocess.run([ohpm, "install", "--all"], cwd=staging, check=True)
                    subprocess.run([hvigor, "--mode", "module", "-p", "product=default", "-p", "module=allblue@default",
                                    "-p", "buildMode=release", "assembleHar", "--no-daemon"], cwd=staging, check=True)
                    har_files = list((staging / "allblue/build").rglob("*.har"))
                    if len(har_files) != 1:
                        raise ValueError(f"expected exactly one Hvigor output HAR, got {len(har_files)}")
                    attach_declarations(har_files[0], temporary, module)
                verify_archive(temporary, inputs)
                temporary.replace(output)
            finally:
                temporary.unlink(missing_ok=True)
            print(output)
    except (OSError, ValueError, tarfile.TarError, subprocess.CalledProcessError) as error:
        sys.exit(f"build-har: {error}")


if __name__ == "__main__":
    main()
