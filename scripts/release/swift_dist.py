"""Stage the Swift overlay and its verified binary dependencies for SwiftPM."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

from catalog import PACKAGES, asset_name, require, sha256
from allblue_resolver import SWIFT_BINARIES, manifest_targets
from public_headers import standalone

NAMES = ("ALLBlue", "ALLBlueHid")


def pins(doc, version):
    base = f"https://github.com/fewensa/allblue/releases/download/v{version}"
    require(doc["version"] == version and doc["base_download_url"] == base, "Unexpected Swift release URL")
    result = {}
    packages = manifest_targets(doc)
    for (pkg, target), name in SWIFT_BINARIES.items():
        row = packages.get(pkg, {}).get("targets", {}).get(target)
        if row is None and name not in NAMES and not doc.get("profiles"):
            continue
        require(row is not None, f"Missing XCFramework pin for {name}")
        asset = asset_name(pkg, version, target)
        digest = row["sha256"]
        require(row["asset"] == asset and re.fullmatch("[0-9a-f]{64}", digest) and digest != "0"*64,
                f"Invalid XCFramework pin for {name}")
        result[name] = (base + "/" + asset, digest)
    return result


def verify_manifest(text, doc, version):
    require(text.startswith("// swift-tools-version: 5.9\n") and ".iOS(.v13)" in text
            and ".macOS(.v10_15)" in text, "Unexpected Swift package compatibility floors")
    pattern = r'\.binaryTarget\(name: "([^"]+)", url: "([^"]+)", checksum: "([^"]+)"\)'
    actual = re.findall(pattern, text)
    expected = [(name, *pin) for name, pin in pins(doc, version).items()]
    require(sorted(actual) == sorted(expected), "Swift binary targets differ from release manifest")


def with_pins(source, declarations):
    declarations = "\n".join(declarations)
    return re.sub(r"(    // BEGIN ALLBLUE NATIVE HASHES\n).*?(    // END ALLBLUE NATIVE HASHES)",
                  lambda match: match[1] + declarations + "\n" + match[2], source, flags=re.S)


def render(source, doc, version):
    return with_pins(source, (f'    .binaryTarget(name: "{name}", url: "{url}", checksum: "{sha}"),'
                             for name, (url, sha) in pins(doc, version).items()))


def stage(directory, readiness, doc, version):
    directory.mkdir()
    for subdir in ("Sources", "Tests"):
        shutil.copytree(Path("swift") / subdir, directory / subdir)
    shutil.copyfile("LICENSE", directory / "LICENSE")
    for pkg, name in zip(PACKAGES, NAMES):
        for path in (f"Sources/{name}", f"Sources/C{name}", f"Tests/{name}Tests"):
            require((directory / path).is_dir(), f"Missing {path}")
        header = pkg.replace("-", "_") + ".h"
        include = directory / "Sources" / ("C" + name) / "include"
        standalone(Path("c/include/allblue") / header, include / header)
        (include / "bridge.h").write_text(f'#pragma once\n#include "{header}"\n')
    text = render(Path("swift/Package.swift").read_text(), doc, version)
    verify_manifest(text, doc, version)
    (directory / "Package.swift").write_text(text)
    shutil.copyfile(Path("swift/README.md"), directory / "README.md")
    readiness.mkdir()
    shutil.copyfile(directory / "Package.swift", readiness / "Package.swift")
    (readiness / "swift-dist-readiness.json").write_text(json.dumps({"version": version, "products": list(pins(doc, version))}))


def verify_consumer_build(directory, dist, doc, version):
    products = pins(doc, version)
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        sdk = root / "sdk"
        shutil.copytree(directory, sdk)
        declarations = []
        for name, (url, digest) in products.items():
            archive = dist / url.rsplit("/", 1)[-1]
            require(sha256(archive) == digest, f"Wrong staged Swift archive: {name}")
            folder = sdk / "Native" / name
            folder.mkdir(parents=True)
            subprocess.run(["unzip", "-q", archive.resolve(), "-d", folder], check=True)
            bundle, = folder.glob("*.xcframework")
            declarations.append(f'    .binaryTarget(name: "{name}", path: "{bundle.relative_to(sdk)}"),')
        manifest = sdk / "Package.swift"
        manifest.write_text(with_pins(manifest.read_text(), declarations))
        consumer = root / "consumer"
        sources = consumer / "Sources/Probe"
        sources.mkdir(parents=True)
        for product, cases in (("ALLBlue", ".ble, .classic, .usb, .serial, .net"),
                               ("ALLBlueWireless", ".ble, .classic, .net")):
            (consumer / "Package.swift").write_text(f"""// swift-tools-version: 5.9
import PackageDescription

let package = Package(name: "Probe", platforms: [.macOS(.v10_15)],
    dependencies: [.package(path: "../sdk")],
    targets: [.executableTarget(name: "Probe", dependencies: [.product(name: "{product}", package: "sdk")])])
""")
            (sources / "main.swift").write_text(f"""import ALLBlue
let expected: Set<Transport> = [{cases}]
precondition(Set(ALLBlue.supportedTransports) == expected)
print("Verified {product} transport profile")
""")
            subprocess.run(["swift", "run", "--jobs", "2", "--package-path", consumer, "Probe"], check=True)


if __name__ == "__main__":
    directory, dist, version = Path("swift-dist"), Path("dist"), os.environ["VERSION"]
    doc = json.loads((dist / "manifest.json").read_bytes())
    stage(directory, Path("swift-dist-readiness"), doc, version)
    if os.environ.get("VERIFY_SWIFT_CONSUMER") == "1":
        verify_consumer_build(directory, dist, doc, version)
