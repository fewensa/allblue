"""Assemble the public Maven repository on a branch independent of the source tree."""
from datetime import datetime, timezone
import hashlib
from pathlib import Path
import shutil
import subprocess
from xml.etree import ElementTree as ET

from catalog import MAVEN, VERSION, maven_path, require

BRANCH = "maven-repo"
REMOTE = "https://github.com/fewensa/allblue.git"
CHECKSUMS = ("md5", "sha1", "sha256")


def checkout(repo, remote=REMOTE):
    # A new orphan branch still needs the same object format as the remote.
    ref = f"refs/heads/{BRANCH}"
    refs = subprocess.check_output(["git", "ls-remote", remote, "HEAD", ref], text=True)
    hashes = {name: oid for oid, name in (line.split() for line in refs.splitlines())}
    fmt = "sha256" if len(hashes.get("HEAD", "")) == 64 else "sha1"
    subprocess.run(["git", "init", "--object-format=" + fmt, "-b", BRANCH, repo], check=True)
    if ref in hashes:
        subprocess.run(["git", "-C", repo, "fetch", "--depth=1", "--no-tags", remote, ref], check=True)
        subprocess.run(["git", "-C", repo, "checkout", "-B", BRANCH, "FETCH_HEAD"], check=True)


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
                shutil.copyfile(path, directory / path.name)
                write_checksums(directory / path.name)
        merge_metadata(directory.parent, version)


def push(repo, version, remote=REMOTE):
    git = ["git", "-C", repo]
    subprocess.run([*git, "add", "--force", "io/allblue"], check=True)
    if not subprocess.run([*git, "diff", "--cached", "--quiet"], check=False).returncode:
        return
    subprocess.run([*git, "-c", "user.name=github-actions[bot]", "-c",
                    "user.email=41898282+github-actions[bot]@users.noreply.github.com",
                    "commit", "-m", f"Publish Maven artifacts for {version}"], check=True)
    subprocess.run([*git, "-c", "credential.helper=", "-c", "credential.helper=!gh auth git-credential",
                    "push", "--atomic", remote, f"HEAD:refs/heads/{BRANCH}"], check=True)
