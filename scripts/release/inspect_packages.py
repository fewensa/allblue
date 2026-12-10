"""Inspect final package payloads, including native data and target architectures."""
import ast
import io
import json
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import PurePosixPath
import tarfile
import zipfile
from xml.etree import ElementTree

from catalog import (ADDONS, ANDROID_MAVEN, DESKTOP, LEGACY_MAVEN, MAVEN, NPM, NUGET, OHOS_ABIS,
                     OHOS_LIBRARIES, OHOS_SUFFIXES, PACKAGES, PLATFORMS, PROFILE_PACKAGES,
                     SUFFIXES, asset_name, layout, member, maven_path, release_targets, require,
                     sha256)


from publish_maven_repo import checksums


def exact(actual, expected, what):
    actual, expected = sorted(actual), sorted(expected)
    require(actual == expected, f"{what}: missing {set(expected)-set(actual)}, extra or duplicate {set(actual)-set(expected)}")


def assets(version, split=False, ohos=False):
    packages = PACKAGES + PROFILE_PACKAGES if split else PACKAGES
    return {asset_name(pkg, version, target): (pkg, target) for pkg in packages
            for target in release_targets(pkg, split=split, ohos=ohos)}


def release_dist(dist, version, *, require_splits=False, require_ohos=False):
    doc = json.loads((dist / "manifest.json").read_bytes())
    split = require_splits or bool(doc.get("profiles"))
    ohos = require_ohos or any(t in OHOS_SUFFIXES for t in doc["packages"].get("allblue", {}).get("targets", {}))
    expected = assets(version, split, ohos)
    exact((p.name for p in dist.iterdir()), [*expected, "manifest.json", "SHA256SUMS.txt"], "Release files")
    require((doc["schema_version"], doc["version"], doc["tag"]) == (1, version, "v" + version), "Wrong manifest")
    exact(doc["packages"], PACKAGES, "Manifest packages")
    profiles = doc.get("profiles", {})
    exact(profiles, PROFILE_PACKAGES if split else (), "Manifest profiles")
    sums = {}
    for pkg, info in (doc["packages"] | profiles).items():
        targets = info["targets"]
        exact(targets, (t for p, t in expected.values() if p == pkg), pkg)
        for target, row in targets.items():
            name = asset_name(pkg, version, target)
            path = dist / name
            digest = sha256(path)
            require((name, path.stat().st_size, digest) == (row["asset"], row["size_bytes"], row["sha256"]),
                    f"Manifest integrity mismatch: {name}")
            sums[name] = digest
    exact((dist / "SHA256SUMS.txt").read_text().splitlines(),
          (f"{digest}  {name}" for name, digest in sums.items()), "SHA256SUMS.txt")
    return doc


def windows_linkage(archive, stem):
    for member_name in (f"bin/{stem}.dll", f"lib/{stem}.dll.lib"):
        data = archive.read(member_name).lower()
        for stale in (b"allblue_ffi.dll", b"allblue_hid_ffi.dll"):
            require(stale not in data, f"{member_name} references {stale.decode()}")


def macos_linkage(archive, stem):
    dylib, static = f"lib{stem}.dylib", f"lib{stem}.a"
    with tempfile.TemporaryDirectory() as temp:
        for name in (dylib, static):
            (Path(temp) / name).write_bytes(archive.extractfile("lib/" + name).read())
        for arch in ("arm64", "x86_64"):
            if sys.platform == "darwin":
                id_command = ["xcrun", "otool", "-arch", arch, "-D"]
                nm_command = ["xcrun", "nm", "-arch", arch, "-uj"]
            else:
                id_command = ["llvm-objdump", "--macho", "--arch=" + arch, "--dylib-id"]
                nm_command = ["llvm-nm", "--arch=" + arch, "--undefined-only", "--format=just-symbols"]
            ids = subprocess.check_output([*id_command, dylib], cwd=temp, text=True).splitlines()
            require(ids[1:] == ["@rpath/" + dylib], f"Wrong {arch} install name: {ids}")
            symbols = subprocess.check_output([*nm_command, static], cwd=temp, text=True)
            require(not re.search(r"^_?rust_\w+", symbols, re.M), f"Undefined Rust symbol in {arch} {static}")


def split_payloads(dist, version):
    def archive(pkg, target):
        return zipfile.ZipFile(dist / asset_name(pkg, version, target))

    with archive("allblue", "android-universal") as full:
        for pkg in ("allblue", *PROFILE_PACKAGES):
            with archive(pkg, "android-universal") as universal:
                android_payload(universal, pkg, verify_elf=True)
                universal_members = [name for name in universal.namelist() if not name.endswith("/")]
                full_members = [name for name in full.namelist() if not name.endswith("/")]
                exact(universal_members, full_members, f"{pkg} Android AAR members")
                for name in universal_members:
                    if not name.startswith("jni/") or name.endswith("/liballblue_jni.so"):
                        require(universal.read(name) == full.read(name), f"{pkg} changes Android bindings: {name}")
                for target in ("android-arm", "android-arm64"):
                    with archive(pkg, target) as split:
                        android_payload(split, pkg, target)
                        for name in split.namelist():
                            require(split.read(name) == universal.read(name),
                                    f"{pkg} {target} differs from universal: {name}")
            with archive(pkg, "apple-xcframework") as universal, archive(pkg, "ios-xcframework") as ios:
                roots = ("ALLBlue.xcframework/ios-arm64/", "ALLBlue.xcframework/ios-arm64_x86_64-simulator/")
                names = [name for name in universal.namelist() if name.startswith(roots)]
                require(all(any(name.startswith(root) and name.endswith("/ALLBlue") for name in names)
                            for root in roots), f"Missing iOS framework binaries: {pkg}")
                exact((name for name in ios.namelist() if name.startswith(roots)), names, f"{pkg} iOS members")
                for name in names:
                    require(ios.read(name) == universal.read(name), f"{pkg} iOS slice differs: {name}")


OHOS_ELF_MACHINES = {"arm64-v8a": 183, "x86_64": 62}
OHOS_DART_SYMBOLS = (
    "allblue_dart_post_packet",
    "allblue_dart_post_submitted",
    "allblue_dart_post_net",
    "allblue_dart_complete_net",
    "allblue_dart_post_classic",
    "allblue_dart_complete_classic",
)


def check_ohos_elf(data, abi, library, temp):
    machine = OHOS_ELF_MACHINES[abi]
    require(len(data) >= 64 and data[:7] == b"\x7fELF\x02\x01\x01"
            and struct.unpack_from("<HH", data, 16) == (3, machine),
            f"Invalid {abi} OHOS ELF: {library}")
    readelf = shutil.which("llvm-readelf") or shutil.which("readelf")
    nm = shutil.which("llvm-nm")
    if len(data) <= 1024 or not readelf or not nm:
        return
    path = temp / f"{abi}-{library}"
    path.write_bytes(data)
    dynamic = subprocess.check_output([readelf, "-d", str(path)], text=True)
    needed = set(re.findall(r"Shared library: \[([^\]]+)\]", dynamic))
    symbols = set(subprocess.check_output(
        [nm, "--dynamic", "--defined-only", "--extern-only", "--format=just-symbols", str(path)],
        text=True).splitlines())
    if library in ("liballblue.so", "liballblue_hid.so"):
        require("libace_napi.z.so" not in needed, f"Forbidden libace_napi.z.so in {abi}/{library}")
        require("allblue_ohos_register_host" in symbols, f"Missing allblue_ohos_register_host in {abi}/{library}")
        if library == "liballblue.so":
            missing = [sym for sym in OHOS_DART_SYMBOLS if sym not in symbols]
            require(not missing, f"Missing Dart OHOS symbols in {abi}/{library}: {missing}")
    elif library == "liballblue_ohos_napi.so":
        for dep in ("liballblue.so", "liballblue_hid.so", "libace_napi.z.so"):
            require(dep in needed, f"Missing DT_NEEDED {dep} in {abi}/{library}")


def ohos_payloads(dist, version):
    expected_libs = {}
    with tempfile.TemporaryDirectory() as temp_dir:
        temp = Path(temp_dir)
        for abi in OHOS_ABIS:
            path = dist / asset_name("allblue", version, f"ohos-{abi}")
            with tarfile.open(path, "r:gz") as archive:
                for library in OHOS_LIBRARIES:
                    data = archive.extractfile(f"lib/{library}").read()
                    check_ohos_elf(data, abi, library, temp)
                    expected_libs[f"package/libs/{abi}/{library}"] = data
    har_path = dist / asset_name("allblue", version, "ohos-arkts")
    with tarfile.open(har_path, "r:gz") as har:
        names = har.getnames()
        actual_libs = [name for name in names if name.startswith("package/libs/") and name.endswith(".so")]
        exact(actual_libs, expected_libs, "OHOS ArkTS HAR native libraries")
        for member_name, expected in expected_libs.items():
            require(har.extractfile(member_name).read() == expected,
                    f"OHOS HAR library differs from archive: {member_name}")


def native_linkage(dist, version):
    manifest = json.loads((dist / "manifest.json").read_bytes())
    if manifest.get("profiles"):
        split_payloads(dist, version)
    if any(t in OHOS_SUFFIXES for t in manifest["packages"].get("allblue", {}).get("targets", {})):
        ohos_payloads(dist, version)
    for pkg in PACKAGES:
        stem = pkg.replace("-", "_")
        for target in release_targets(pkg, split=False):
            path = dist / asset_name(pkg, version, target)
            if target.startswith("windows-"):
                with zipfile.ZipFile(path) as archive:
                    windows_linkage(archive, stem)
            elif target == "macos-universal":
                with tarfile.open(path) as archive:
                    macos_linkage(archive, stem)


def dart_archive(archive, pkg, *, ohos_hashes=None, require_ohos=True):
    entries = {m.name.removeprefix("./"): m for m in archive.getmembers() if m.isfile()}
    require("pubspec.yaml" in entries, f"Missing {pkg} pubspec")
    require(all(PurePosixPath(name).name != "pubspec_overrides.yaml" for name in entries),
            f"Dependency overrides in {pkg} archive")
    if pkg == "allblue_net":
        for path in ("lib/allblue_net.dart", "lib/src/net_transport.dart"):
            require(path in entries, f"Missing {pkg}/{path}")
    if pkg == "allblue_flutter":
        java = "android/src/main/java/io/allblue/"
        for source in ("flutter/ALLBlueFlutterPlugin", "android/ALLBlueAndroidHost",
                       "android/ALLBlueClassicBridge", "android/BleGattOperations"):
            require(java + source + ".java" in entries, f"Missing {pkg} bridge: {source}")
        if require_ohos or ohos_hashes:
            for path in ("ohos/oh-package.json5", "ohos/hvigorfile.ts", "ohos/native_hashes.ts",
                         "ohos/native_libraries.ts", "ohos/index.ets",
                         "ohos/src/main/ets/AllblueFlutterPlugin.ets",
                         "ohos/src/main/ets/AllblueOhosHost.ets",
                         "ohos/src/main/cpp/types/liballblue_ohos_napi/oh-package.json5",
                         "ohos/src/main/cpp/types/liballblue_ohos_napi/index.d.ts"):
                require(path in entries, f"Missing {pkg} OHOS file: {path}")
        if ohos_hashes:
            text = archive.extractfile(entries["ohos/native_hashes.ts"]).read().decode()
            actual = dict(re.findall(r'"([^"]+)":\s*"([0-9a-f]{64})"', text))
            require(actual == ohos_hashes, f"Incorrect {pkg} OHOS native hashes")
    for name, entry in entries.items():
        path = PurePosixPath(name)
        if path.suffix not in (".gradle", ".kts", ".podspec", ".swift", ".yaml", ".dart", ".ts", ".ets", ".json5"):
            continue
        source = archive.extractfile(entry).read().decode()
        require("../../../../" not in source.replace(chr(92), "/"), f"Out-of-archive path in {pkg}/{name}")
        for framework in re.findall(r"Frameworks/[\w.+-]+\.xcframework", source):
            prefix = str(path.parent / framework) + "/"
            require(prefix + "Info.plist" in entries, f"Missing {framework} in {pkg}/{name}")


def addon(data, platform):
    system, arch = platform.split("-")
    arm = arch == "arm64"
    if system == "linux":
        valid = data.startswith(b"\x7fELF\x02\x01") and struct.unpack_from("<HH", data, 16) == (3, 183 if arm else 62)
    elif system == "darwin":
        valid = data.startswith(b"\xcf\xfa\xed\xfe") and struct.unpack_from("<I", data, 4)[0] == (0x100000c if arm else 0x1000007)
    else:
        offset, = struct.unpack_from("<I", data, 60)
        valid = data.startswith(b"MZ") and data[offset:offset+4] == b"PE\0\0" and struct.unpack_from("<H", data, offset+4)[0] == (0xaa64 if arm else 0x8664)
    require(valid, f"Wrong native library architecture: {platform}")


# Resource keys must match NativeLibraryLoader.platform() and Java's os.arch.
JNI_TARGETS = {
    "linux-amd64/liballblue_jni.so": "linux-x64",
    "linux-aarch64/liballblue_jni.so": "linux-arm64",
    "windows-amd64/allblue_jni.dll": "win32-x64",
    "windows-aarch64/allblue_jni.dll": "win32-arm64",
    "macos-x86_64/liballblue_jni.dylib": "darwin-x64",
    "macos-aarch64/liballblue_jni.dylib": "darwin-arm64",
}


def desktop_jni(files):
    for suffix, platform in JNI_TARGETS.items():
        name = "io/allblue/jni/" + suffix
        require(name in files, f"Missing desktop JNI bridge: {name}")
        addon(files[name], platform)


ANDROID_CLASSES = ("android/ALLBlueAndroid", "android/ALLBlueNetBridge", "android/ALLBlueWifiHotspotBridge",
                   "core/ALLBlueChannel", "java/NativeChannel", "jni/CoreNative", "jni/NetNative")


def android_payload(archive, pkg, target="android-universal", *, verify_elf=False):
    libraries = layout(pkg, target)[1]
    if pkg != "allblue-hid":
        libraries += [n.replace("/liballblue.so", "/liballblue_jni.so") for n in libraries]
        with zipfile.ZipFile(io.BytesIO(archive.read("classes.jar"))) as classes:
            for name in ANDROID_CLASSES:
                require("io/allblue/" + name + ".class" in classes.namelist(), f"Missing Android class: {name}")
    exact((n for n in archive.namelist() if n.startswith("jni/") and n.endswith(".so")),
          libraries, f"{pkg} Android JNI libraries")

    if verify_elf:
        machines = {"arm64-v8a": (2, 183), "armeabi-v7a": (1, 40), "x86_64": (2, 62), "x86": (1, 3)}
        for name in libraries:
            abi = name.split("/")[1]
            with archive.open(name) as stream:
                header = stream.read(20)
            elf_class, machine = machines[abi]
            require(len(header) == 20 and header[:6] == b"\x7fELF" + bytes([elf_class, 1])
                    and struct.unpack_from("<HH", header, 16) == (3, machine), f"Invalid {abi} ELF: {name}")


def prebuilds(directory):
    expected = [Path(pkg, platform, name) for pkg, name in ADDONS.items() for platform in PLATFORMS]
    exact((p.relative_to(directory) for p in directory.rglob("*") if p.is_file()), expected, "Node prebuilds")
    for path in expected:
        addon((directory / path).read_bytes(), path.parts[1])


def package_hashes(dist, pkg):
    rows = json.loads((dist / "manifest.json").read_bytes())["packages"][pkg]["targets"]
    return {row["asset"]: row["sha256"] for target, row in rows.items() if target in SUFFIXES}


def maven_package(repo, artifact, version, dist):
    ext = MAVEN[artifact]
    pom = ElementTree.parse(repo / maven_path(artifact, version, "pom")).getroot()
    require(pom.tag == "{http://maven.apache.org/POM/4.0.0}project", f"Invalid POM: {artifact}")
    expected = {"groupId": "io.allblue", "artifactId": artifact, "version": version,
                "packaging": ext, "url": "https://github.com/fewensa/allblue"}
    for field, value in expected.items():
        require(pom.findtext("{*}" + field, "jar" if field == "packaging" else "") == value,
                f"Wrong Maven {field}: {artifact}")
    for field in ("name", "description", "licenses/license/name", "developers/developer/id", "scm/connection"):
        require(pom.findtext("{*}" + field.replace("/", "/{*}")), f"Missing {field}: {artifact}")
    path = repo / maven_path(artifact, version, ext)
    with zipfile.ZipFile(path) as archive:
        if ext == "aar":
            pkg, target = ANDROID_MAVEN[artifact]
            deps = pom.findall("{*}dependencies/{*}dependency")
            if artifact == "allblue-hid-android":
                fields = ("groupId", "artifactId", "version", "scope")
                require(len(deps) == 1 and [deps[0].findtext("{*}" + key) for key in fields] ==
                        ["io.allblue", "allblue-hid", version, "compile"] and
                        deps[0].findtext("{*}optional", "false") == "false",
                        "Expected compile dependency on the matching io.allblue:allblue-hid")
                if "classes.jar" in archive.namelist():
                    with zipfile.ZipFile(io.BytesIO(archive.read("classes.jar"))) as classes:
                        require(not any(n.startswith("io/allblue/hid/") and n.endswith(".class")
                                        for n in classes.namelist()), "Duplicate HID API in Android AAR")
            else:
                require(not deps, f"Unexpected AAR dependencies: {artifact}")
            android_payload(archive, pkg, target)
            require(sha256(path) == sha256(dist / asset_name(pkg, version, target)),
                    f"Wrong release AAR: {artifact}")
        else:
            require(any(n.endswith(".class") for n in archive.namelist()), f"Empty JAR: {artifact}")
            if artifact == "allblue-hid":
                require("io/allblue/hid/ALLBlueHidDevice.class" in archive.namelist(), "Missing Java HID API")
            if artifact == "allblue-jni":
                expected = sorted(f"{name}={digest}" for pkg in PACKAGES
                                  for name, digest in package_hashes(dist, pkg).items())
                exact(archive.read("io/allblue/native-hashes.properties").decode().splitlines(),
                      expected, "Maven native hashes")
                desktop_jni({n: archive.read(n) for n in archive.namelist()
                             if n.startswith("io/allblue/jni/") and n.endswith((".dll", ".so", ".dylib"))})


def maven_repo(repo, version, dist):
    manifest = json.loads((dist / "manifest.json").read_bytes())
    for artifact in MAVEN if manifest.get("profiles") else LEGACY_MAVEN:
        ext = MAVEN[artifact]
        maven_package(repo, artifact, version, dist)
        payload = repo / maven_path(artifact, version, ext)
        metadata = payload.parent.parent / "maven-metadata.xml"
        doc = ElementTree.parse(metadata)
        versions = [node.text for node in doc.findall("versioning/versions/version")]
        require(doc.findtext("groupId") == "io.allblue" and doc.findtext("artifactId") == artifact
                and version in versions, f"Invalid Maven metadata: {artifact}")
        for path in (payload, payload.with_suffix(".pom"), metadata):
            for sidecar, digest in checksums(path):
                require(sidecar.read_text().strip() == digest, f"Wrong Maven checksum: {sidecar.name}")


def npm_dependencies(name, dependencies, version):
    if name == NPM["miniapp"]:
        require(dependencies == {NPM["core"]: version}, "Unexpected miniapp dependencies")
    elif name == NPM["net"]:
        require(dependencies == {NPM["core"]: version, NPM["node"]: version}, "Incorrect net dependencies")
    elif name == NPM["allblue"]:
        require(dependencies.get(NPM["net"]) == version, "Incorrect umbrella net dependency")
        require(dependencies.get(NPM["miniapp"]) == version, "Incorrect umbrella miniapp dependency")


def package_exports(archive, doc, pkg):
    direct = doc["name"] == NPM[pkg]
    stem, key = ("index", ".") if direct else (pkg, "./" + pkg)
    entries = doc["exports"][key]
    files = archive.getnames()
    for condition, runtime, types in (("import", "mjs", "d.mts"), ("require", "js", "d.ts")):
        for field, ext in (("default", runtime), ("types", types)):
            path = f"build/{stem}.{ext}"
            require(entries[condition][field] == "./" + path and "package/" + path in files,
                    f"Missing {doc['name']} {key} {condition} {field}")
    if direct:
        require("package/README.md" in files, f"Missing {pkg} README")
        require(not any(f.endswith((".wasm", ".node")) for f in files), f"Unexpected {pkg} binary")


def npm_tarball(path, name, version, dist, nodes=None):
    pkg = next(key for key, value in NPM.items() if value == name)
    with tarfile.open(path) as archive:
        manifest = archive.extractfile("package/package.json").read()
        doc = json.loads(manifest)
        require((doc["name"], doc["version"]) == (name, version) and b"workspace:*" not in manifest,
                f"Invalid npm manifest: {name}")
        npm_dependencies(name, doc.get("dependencies", {}), version)
        for subpath in ("miniapp", "net"):
            if pkg in (subpath, "allblue"):
                package_exports(archive, doc, subpath)
        if pkg in ADDONS:
            native = "allblue" if pkg == "node" else "allblue-hid"
            expected = package_hashes(dist, native).items()
            for ext in ("js", "mjs"):
                text = archive.extractfile(f"package/build/native_hashes.{ext}").read().decode()
                exact(re.findall(r'"([^"]+)":\s*"([^"]+)"', text), expected, f"{name} native hashes")
        for platform in PLATFORMS if pkg in ADDONS else ():
            file = Path(platform, ADDONS[pkg])
            data = archive.extractfile("package/prebuilds/" + file.as_posix()).read()
            addon(data, platform)
            if nodes is not None:
                require(data == (nodes / pkg / file).read_bytes(), f"Addon mismatch: {file}")
        if pkg == "web":
            _, wasm = member(dist, "allblue", version, "wasm32")
            require(archive.extractfile("package/build/allblue_wasm.wasm").read() == wasm, "WASM mismatch")


def wheels(directory, pkg, version, dist):
    stem = pkg.replace("-", "_")
    prefix = f"{stem}-{version}"
    sdist = prefix + ".tar.gz"
    exact((p.name for p in directory.iterdir()), [sdist, *(f"{prefix}-py3-none-{tag}.whl" for tag, _ in DESKTOP.values())], pkg)
    expected = package_hashes(dist, pkg)

    def verify_hashes(source):
        module = ast.parse(source)
        assignment, = module.body
        require(isinstance(assignment, ast.Assign) and assignment.targets[0].id == "NATIVE_HASHES"
                and ast.literal_eval(assignment.value) == expected, f"Wrong Python hash table: {pkg}")

    with tarfile.open(directory / sdist) as archive:
        verify_hashes(archive.extractfile(f"{prefix}/src/{stem}/_native_hashes.py").read())
        require(f"Version: {version}" in archive.extractfile(f"{prefix}/PKG-INFO").read().decode().splitlines(), sdist)
    for target, (tag, _) in DESKTOP.items():
        name, data = member(dist, pkg, version, target)
        with zipfile.ZipFile(directory / f"{prefix}-py3-none-{tag}.whl") as archive:
            verify_hashes(archive.read(f"{stem}/_native_hashes.py"))
            require(f"Tag: py3-none-{tag}" in archive.read(f"{prefix}.dist-info/WHEEL").decode().splitlines(), tag)
            require(archive.read(f"{stem}/_libs/{name}") == data, f"Wrong wheel payload: {pkg} {tag}")


def nuget(path, pkg, version, dist):
    from xml.etree import ElementTree
    with zipfile.ZipFile(path) as archive:
        spec = ElementTree.fromstring(archive.read(NUGET[pkg] + ".nuspec"))
        for key, value in (("id", NUGET[pkg]), ("version", version)):
            require(spec.findtext("{*}metadata/{*}" + key) == value, f"Wrong NuGet {key}")
        assembly = archive.read(f"lib/net8.0/{NUGET[pkg]}.dll")
        for asset, digest in package_hashes(dist, pkg).items():
            require(all(value.encode("utf-16le") in assembly for value in (asset, digest)),
                    f"Missing compiled release pin in {NUGET[pkg]}: {asset}")
        for target, (_, rid) in DESKTOP.items():
            name, data = member(dist, pkg, version, target)
            require(archive.read(f"runtimes/{rid}/native/{name}") == data, f"Wrong NuGet payload: {pkg} {rid}")


if __name__ == "__main__":
    native_linkage(Path(sys.argv[1]), sys.argv[2])
