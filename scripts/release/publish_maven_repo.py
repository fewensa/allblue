"""Assemble and publish Maven artifacts without changing other mirror content."""
from datetime import datetime, timezone
import hashlib
from pathlib import Path
import shutil
import subprocess
from xml.etree import ElementTree as ET

from catalog import MAVEN, VERSION, maven_path, require

MIRROR = "https://github.com/fewensa/allblue-release.git"
MIRROR_SSH = "git@github.com:fewensa/allblue-release.git"
CHECKSUMS = ("md5", "sha1", "sha256")


def checkout(repo, remote=MIRROR, branch="main", commit=None):
    subprocess.run(["git", "clone", "--branch", branch, "--depth=1", "--no-tags",
                    remote, repo], check=True)
    if commit:
        head = subprocess.check_output(["git", "-C", repo, "rev-parse", "HEAD"], text=True).strip()
        require(head == commit, f"{branch} changed during staging. Retry the Maven publish.")


def checksums(path):
    data = path.read_bytes()
    for alg in CHECKSUMS:
        yield Path(f"{path}.{alg}"), hashlib.new(alg, data).hexdigest()


def write_checksums(path):
    for sidecar, digest in checksums(path):
        sidecar.write_text(digest + "\n")


def merge_metadata(directory, version):
    path = directory / "maven-metadata.xml"
    versions = set()
    if path.exists():
        versions.update(node.text for node in ET.parse(path).findall("./versioning/versions/version"))
        if version in versions:
            return
    versions.add(version)
    ordered = sorted(versions, key=lambda value: tuple(map(int, value.split("."))))
    root = ET.Element("metadata")
    ET.SubElement(root, "groupId").text = "io.allblue"
    ET.SubElement(root, "artifactId").text = directory.name
    info = ET.SubElement(root, "versioning")
    for field in ("latest", "release"):
        ET.SubElement(info, field).text = ordered[-1]
    listing = ET.SubElement(info, "versions")
    for value in ordered:
        ET.SubElement(listing, "version").text = value
    ET.SubElement(info, "lastUpdated").text = datetime.now(timezone.utc).strftime("%Y%m%d%H%M%S")
    ET.indent(root)
    ET.ElementTree(root).write(path, encoding="utf-8", xml_declaration=True)
    write_checksums(path)


def stage(source, repo, version, dry_run):
    require(VERSION.fullmatch(version), "Invalid release version")
    for artifact, ext in MAVEN.items():
        relative = Path(maven_path(artifact, version, ext)).parent
        directory = repo / relative
        # A live retry keeps the previously published bytes for this coordinate.
        if dry_run or not directory.exists():
            directory.mkdir(parents=True, exist_ok=True)
            for path in (source / relative).iterdir():
                if path.suffix.removeprefix(".") in CHECKSUMS:
                    continue
                shutil.copyfile(path, directory / path.name)
                write_checksums(directory / path.name)
        merge_metadata(directory.parent, version)


def push(repo, version, remote, branch="main", prefix=Path(".")):
    git = ["git", "-C", repo]
    subprocess.run([*git, "add", "--force", prefix / "io/allblue"], check=True)
    if not subprocess.run([*git, "diff", "--cached", "--quiet"], check=False).returncode:
        return
    subprocess.run([*git, "-c", "user.name=github-actions[bot]", "-c",
                    "user.email=41898282+github-actions[bot]@users.noreply.github.com",
                    "commit", "-m", f"Publish Maven artifacts for {version}"], check=True)
    subprocess.run([*git, "-c", "credential.helper=", "-c", "credential.helper=!gh auth git-credential",
                    "push", "--atomic", remote, f"HEAD:refs/heads/{branch}"], check=True)
