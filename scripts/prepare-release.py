#!/usr/bin/env python3
"""Prepare, validate, and gate two-phase verified ALLBlue releases."""
import argparse
import importlib.util
import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

from allblue_resolver import MIRROR, PACKAGES, ROOT, SUFFIXES, VERSION, asset_name, sha256


HEX64 = re.compile(r"[0-9a-f]{64}")
COMMIT_RE = re.compile(r"[0-9a-fA-F]{40}(?:[0-9a-fA-F]{24})?")
SUM_LINE = re.compile(r"^([0-9a-f]{64})  (.+)$")
ALLOWED_EXTRA_FILES = frozenset({"README.md", "CHANGELOG.md"})
PROPS_REL = "jvm/allblue-jni/src/main/resources/io/allblue/native-hashes.properties"


def load_sync_module():
    path = Path(__file__).resolve().with_name("sync-sdk-hashes.py")
    spec = importlib.util.spec_from_file_location("sync_sdk_hashes", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"Unable to load {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def expected_matrix(version):
    if not VERSION.fullmatch(version):
        raise ValueError(f"Invalid SemVer version: {version}")
    return sorted(
        (asset_name(pkg, version, target), pkg, target)
        for pkg in PACKAGES for target in SUFFIXES
        if (pkg, target) != ("allblue-hid", "wasm32")
    )


def workspace_version(repo_root):
    cargo_toml = (repo_root / "rust/Cargo.toml").read_text(encoding="utf-8")
    match = re.search(r'(?ms)^\[workspace\.package\].*?^version\s*=\s*"([^"]+)"', cargo_toml)
    if not match or not VERSION.fullmatch(match.group(1)):
        raise ValueError("Unable to read valid [workspace.package] version from rust/Cargo.toml")
    return match.group(1)


def detect_swift_base_url(repo_root, version):
    swift_path = repo_root / "swift/Package.swift"
    default_base = f"{MIRROR}/v{version}"
    if not swift_path.is_file():
        return default_base
    asset = re.escape(asset_name("allblue", version, "apple-xcframework"))
    pattern = rf'\.binaryTarget\(\s*name:\s*"ALLBlue",\s*url:\s*"([^"]+)/{asset}",\s*checksum:\s*"[0-9a-f]{{64}}"\s*\)'
    match = re.search(pattern, swift_path.read_text(encoding="utf-8"))
    return match.group(1) if match else default_base


def check_populated(repo_root, version, sync_mod):
    version = version or workspace_version(repo_root)
    expected_assets = {asset: (pkg, target) for asset, pkg, target in expected_matrix(version)}
    props_path = repo_root / PROPS_REL
    if not props_path.is_file():
        raise ValueError(f"Missing SDK hash-pin file: {PROPS_REL}")
    pins = {}
    for raw in props_path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line:
            continue
        if "=" not in line:
            raise ValueError(f"Malformed pin entry in {PROPS_REL}: {line}")
        asset, digest = line.split("=", 1)
        if asset in pins or not HEX64.fullmatch(digest) or digest == "0" * 64:
            raise ValueError(f"Invalid or duplicate SHA-256 pin for {asset} in {PROPS_REL}")
        pins[asset] = digest

    missing = sorted(set(expected_assets) - set(pins))
    extra = sorted(set(pins) - set(expected_assets))
    if missing or extra:
        parts = []
        if missing:
            parts.append(f"{len(missing)}/{len(expected_assets)} missing (e.g. {missing[0]})")
        if extra:
            parts.append(f"{len(extra)} unexpected (e.g. {extra[0]})")
        raise ValueError(f"Incomplete SDK hash pins for v{version} in {PROPS_REL}: " + "; ".join(parts))

    base_url = detect_swift_base_url(repo_root, version)
    rows = sorted((asset, pins[asset], pkg, target) for asset, (pkg, target) in expected_assets.items())
    drifted = []
    for _, rel_path, pkg in sync_mod.OUTPUTS:
        path = repo_root / rel_path
        if not path.is_file():
            drifted.append(f"{rel_path} (missing)")
            continue
        selected = [row for row in rows if pkg is None or row[2] == pkg]
        if path.read_bytes() != sync_mod.render(path, selected, base_url).encode("utf-8"):
            drifted.append(rel_path)
    if drifted:
        raise ValueError(f"Empty or drifted SDK hash-pin files for v{version}: " + ", ".join(drifted))
    return version, len(rows)


def verify_promotion_diff(repo_root, rev_range, sync_mod):
    if "..." in rev_range or rev_range.count("..") != 1:
        raise ValueError(f"Expected <source_commit>..<target_commit>, got: {rev_range}")
    src, dst = rev_range.split("..", 1)
    if not src or not dst or src.startswith("-") or dst.startswith("-"):
        raise ValueError(f"Invalid commit range: {rev_range}")
    for ref in (src, dst):
        probe = subprocess.run(
            ["git", "-C", str(repo_root), "rev-parse", "--verify", "--quiet", f"{ref}^{{commit}}"],
            stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True,
        )
        if probe.returncode != 0:
            raise ValueError(f"Unknown Git commit in promotion range: {ref}")

    diff = subprocess.check_output(["git", "-C", str(repo_root), "diff", "--name-only", "-z", src, dst, "--"])
    changed = [path for path in diff.decode("utf-8").split("\0") if path]
    allowed = {rel_path for _, rel_path, _ in sync_mod.OUTPUTS} | ALLOWED_EXTRA_FILES
    disallowed = sorted(path for path in changed if path not in allowed)
    if disallowed:
        raise ValueError("Promotion diff modifies non-metadata files: " + ", ".join(disallowed))
    return changed


def validate_dist(dist_dir, sync_mod, require_archives=False):
    manifest_path = dist_dir / "manifest.json"
    if not manifest_path.is_file():
        raise ValueError(f"Missing release manifest: {manifest_path}")
    manifest = json.loads(manifest_path.read_bytes())
    version = manifest.get("version", "")
    commit_sha = manifest.get("commit_sha", "")
    if manifest.get("schema_version") != 1:
        raise ValueError(f"Unsupported manifest schema_version: {manifest.get('schema_version')}")
    if not VERSION.fullmatch(version) or manifest.get("tag") != f"v{version}":
        raise ValueError(f"Manifest version/tag mismatch: {version} / {manifest.get('tag')}")
    if not COMMIT_RE.fullmatch(commit_sha):
        raise ValueError(f"Invalid manifest commit_sha: {commit_sha}")

    rows = sync_mod.read_pins(manifest)
    expected = {(pkg, target) for _, pkg, target in expected_matrix(version)}
    if {(pkg, target) for _, _, pkg, target in rows} != expected or len(rows) != 19:
        raise ValueError(f"Manifest must contain the complete 19-asset matrix, found {len(rows)} assets")
    if any(digest == "0" * 64 for _, digest, _, _ in rows):
        raise ValueError("Manifest contains an invalid all-zero SHA-256 digest")

    sums_path = dist_dir / "SHA256SUMS.txt"
    if sums_path.is_file():
        sums = {}
        for line in sums_path.read_text(encoding="utf-8").splitlines():
            match = SUM_LINE.fullmatch(line)
            if not match:
                raise ValueError(f"Malformed SHA256SUMS.txt line: {line}")
            sums[match.group(2)] = match.group(1)
        if sums != {asset: digest for asset, digest, _, _ in rows}:
            raise ValueError("SHA256SUMS.txt entries do not match manifest.json")
    elif require_archives:
        raise ValueError(f"Missing checksum file: {sums_path}")

    if require_archives or any((dist_dir / asset).is_file() for asset, _, _, _ in rows):
        missing = [asset for asset, _, _, _ in rows if not (dist_dir / asset).is_file()]
        if missing:
            raise ValueError("Missing release archives in dist directory: " + ", ".join(missing))
        for asset, digest, _, _ in rows:
            if sha256(dist_dir / asset) != digest:
                raise ValueError(f"Archive SHA-256 mismatch for {asset}")
    return manifest


def prepare_from_dist(repo_root, dist_dir, run_id, sync_mod):
    manifest = validate_dist(dist_dir, sync_mod, require_archives=bool(run_id))
    manifest_path = dist_dir / "manifest.json"
    sync_mod.synchronize(argparse.Namespace(manifest=manifest_path, repo_root=repo_root, check=False, create_missing=False))
    version, count = check_populated(repo_root, manifest["version"], sync_mod)
    if sync_mod.synchronize(argparse.Namespace(manifest=manifest_path, repo_root=repo_root, check=True, create_missing=False)):
        raise ValueError("SDK hash-pin files drifted immediately after synchronization")

    source_commit = manifest["commit_sha"]
    run_ref = run_id or "<run-id>"
    print(f"Prepared {len(sync_mod.OUTPUTS)} SDK hash-pin files for v{version} ({count} assets, commit {source_commit}).")
    print("\nNext steps:")
    print("  1. Review and commit only the synced SDK hash-pin files:")
    print("     git add c/ dart/ go/ python/ ts/ jvm/ zig/ dotnet/ swift/")
    print(f'     git commit -m "chore(release): sync SDK SHA-256 pins for v{version}"')
    print("  2. Push main and tag (auto-promotes verified dry-run artifacts):")
    print(f"     git tag v{version} && git push origin main v{version}")
    print("  3. Or trigger explicit promotion via workflow_dispatch:")
    print(f"     gh workflow run release.yml --ref main -f dry_run=false -f version={version} -f promote_run_id={run_ref}")


def download_run_dist(repo_root, run_id, target_dir):
    if not run_id.isdigit():
        raise ValueError(f"Expected numeric workflow run ID for --run-id, got: {run_id}")
    if not shutil.which("gh"):
        raise ValueError("GitHub CLI (gh) is required for --run-id")
    subprocess.run(
        ["gh", "run", "download", run_id, "-n", "release-dist", "-D", str(target_dir)],
        cwd=repo_root, check=True,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo-root", type=Path, default=ROOT)
    parser.add_argument("--run-id", help="Green release.yml dry-run workflow ID to download release-dist from")
    parser.add_argument("--dist-dir", type=Path, help="Local release-dist directory with manifest.json")
    parser.add_argument("--check-populated", action="store_true", help="Verify all 13 SDK pin files are populated")
    parser.add_argument("--version", help="Release SemVer X.Y.Z for --check-populated (default: rust/Cargo.toml)")
    parser.add_argument("--verify-promotion-diff", metavar="SOURCE..TARGET",
                        help="Verify only allowed release-metadata files changed between commits")
    args = parser.parse_args()
    modes = sum(bool(flag) for flag in (args.run_id, args.dist_dir, args.check_populated, args.verify_promotion_diff))
    if modes != 1:
        parser.exit(2, "Specify exactly one of --run-id, --dist-dir, --check-populated, or --verify-promotion-diff.\n")
    try:
        sync_mod = load_sync_module()
        if args.check_populated:
            version, count = check_populated(args.repo_root, args.version, sync_mod)
            print(f"Verified {len(sync_mod.OUTPUTS)} SDK hash-pin files for v{version} ({count} assets).")
        elif args.verify_promotion_diff:
            changed = verify_promotion_diff(args.repo_root, args.verify_promotion_diff, sync_mod)
            print(f"Verified promotion diff ({len(changed)} metadata file(s) changed).")
        elif args.run_id:
            with tempfile.TemporaryDirectory(prefix="allblue-prepare-release-") as tmp:
                dist_dir = Path(tmp)
                download_run_dist(args.repo_root, args.run_id, dist_dir)
                prepare_from_dist(args.repo_root, dist_dir, args.run_id, sync_mod)
        else:
            prepare_from_dist(args.repo_root, args.dist_dir, None, sync_mod)
    except (OSError, KeyError, TypeError, ValueError, subprocess.CalledProcessError) as exc:
        parser.exit(1, f"{exc}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
