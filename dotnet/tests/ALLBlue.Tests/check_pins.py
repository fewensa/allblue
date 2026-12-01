"""Check both packaged pin files against the release script in an isolated tree."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "scripts"))
from allblue_resolver import PACKAGES, SUFFIXES, asset_name

PROPS = Path("dotnet/eng/NativeArtifactHashes.props")
CS = Path("dotnet/src/ALLBlue/Resolver/NativeHashes.g.cs")
version = ET.parse(ROOT / "dotnet/Directory.Build.props").findtext(".//Version")
packages = {}
assets = {asset_name(pkg, version, target): (pkg, target) for pkg in PACKAGES for target in SUFFIXES}
for row in ET.parse(ROOT / PROPS).iter("NativeArtifactHash"):
    name = row.attrib["Include"]
    pkg, target = assets[name]
    packages.setdefault(pkg, {"targets": {}})["targets"][target] = {"asset": name, "sha256": row.attrib["Sha256"]}

with tempfile.TemporaryDirectory() as folder:
    staging = Path(folder)
    (staging / CS.parent).mkdir(parents=True)
    manifest = staging / "manifest.json"
    manifest.write_text(json.dumps({"schema_version": 1, "version": version, "packages": packages,
                                   "base_download_url": "https://github.com/fewensa/allblue/releases/download"}))
    command = [sys.executable, str(ROOT / "scripts/sync-sdk-hashes.py"), "--manifest", str(manifest),
               "--repo-root", folder]
    subprocess.run(command, check=True)
    for pin_file in (PROPS, CS):
        assert (staging / pin_file).read_bytes() == (ROOT / pin_file).read_bytes(), pin_file
    subprocess.run([*command, "--check"], check=True)
