"""Stage the Swift overlay and its verified binary dependencies for SwiftPM."""
import json
import os
from pathlib import Path
import re
import shutil

from catalog import PACKAGES, asset_name, require

NAMES = ("ALLBlue", "ALLBlueHid")


def pins(doc, version):
    base = f"https://github.com/fewensa/allblue/releases/download/v{version}"
    require(doc["version"] == version and doc["base_download_url"] == base, "Unexpected Swift release URL")
    result = {}
    for pkg, name in zip(PACKAGES, NAMES):
        row = doc["packages"][pkg]["targets"]["apple-xcframework"]
        asset = asset_name(pkg, version, "apple-xcframework")
        digest = row["sha256"]
        require(row["asset"] == asset and re.fullmatch("[0-9a-f]{64}", digest) and digest != "0"*64,
                f"Invalid XCFramework pin for {name}")
        result[name] = (base + "/" + asset, digest)
    return result


def verify_manifest(text, doc, version):
    pattern = r'\.binaryTarget\(name: "([^"]+)", url: "([^"]+)", checksum: "([^"]+)"\)'
    actual = re.findall(pattern, text)
    expected = [(name, *pin) for name, pin in pins(doc, version).items()]
    require(sorted(actual) == sorted(expected), "Swift binary targets differ from release manifest")


def render(source, doc, version):
    # Reuse the overlay, C bridge, resources, tests, products and Apple linker
    # settings from the source package. Only native dependency selection changes.
    settings = source[source.index("    let apple ="):source.index("    var dependencies:")]
    targets = source[source.index('    let bridge ='):source.index("let package =")]
    package = source[source.index("let package ="):source.index("    targets: (local")]
    declarations = "\n".join(f'    .binaryTarget(name: "{name}", url: "{url}", checksum: "{sha}"),'
                             for name, (url, sha) in pins(doc, version).items())
    return f"""{source.splitlines()[0]}
import PackageDescription

let binaries: [Target] = [
{declarations}
]

func targets(_ name: String) -> [Target] {{
{settings}    let dependencies: [Target.Dependency] = [.target(name: name + "Native")]
{targets.replace('sdkPath + ', '')}{package}    targets: binaries.map {{
        .binaryTarget(name: $0.name + "Native", url: $0.url!, checksum: $0.checksum!)
    }} + targets("ALLBlue") + targets("ALLBlueHid")
)
"""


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
        shutil.copyfile(Path("c/include/allblue") / header, include / header)
        (include / "bridge.h").write_text(f'#pragma once\n#include "{header}"\n')
    text = render(Path("swift/Package.swift").read_text(), doc, version)
    verify_manifest(text, doc, version)
    (directory / "Package.swift").write_text(text)
    (directory / "README.md").write_text(
        f'# ALLBlue for Swift\n\nAdd the package dependency and select `ALLBlue` or `ALLBlueHid`.\n\n'
        f'```swift\n.package(url: "https://github.com/fewensa/allblue-swift", from: "{version}")\n```\n\n'
        'See [ALLBlue](https://github.com/fewensa/allblue) for documentation and source.\n')
    readiness.mkdir()
    shutil.copyfile(directory / "Package.swift", readiness / "Package.swift")
    (readiness / "swift-dist-readiness.json").write_text(json.dumps({"version": version, "products": NAMES}))


if __name__ == "__main__":
    stage(Path("swift-dist"), Path("swift-dist-readiness"),
          json.loads(Path("dist/manifest.json").read_bytes()), os.environ["VERSION"])
