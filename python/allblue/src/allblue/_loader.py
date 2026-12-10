"""Locate the ABI library and bundle it when building a platform wheel."""
from __future__ import annotations

from functools import lru_cache
from importlib import import_module, util
import os
import re
from pathlib import Path
import shutil
import subprocess
import sys
import sysconfig
from typing import Any

PACKAGE = "allblue"
MODULE = PACKAGE.replace("-", "_")
VERSION = "0.2.11"


def _member() -> Path:
    if sys.platform == "win32":
        return Path("bin") / f"{MODULE}.dll"
    suffix = "dylib" if sys.platform == "darwin" else "so"
    return Path("lib") / f"lib{MODULE}.{suffix}"


def _reference_path() -> Path:
    local = Path(__file__).with_name("_release.py")
    if local.is_file():
        return local
    # In a checkout both distributions consume the repository implementation.
    return Path(__file__).resolve().parents[4] / "scripts/allblue_resolver.py"


@lru_cache(maxsize=1)
def _reference() -> Any:
    path = _reference_path()
    spec = util.spec_from_file_location(f"{MODULE}._release", path)
    if spec is None or spec.loader is None:
        raise ImportError(f"Cannot load release resolver from {path}")
    reference = util.module_from_spec(spec)
    spec.loader.exec_module(reference)
    return reference


def _from_directory(directory: Path, name: str) -> Path:
    for candidate in (directory / name, directory / name.replace(".", "_ffi.", 1)):
        if candidate.is_file():
            return candidate.resolve()
    raise FileNotFoundError(f"Missing {name} in {directory}")


def _from_source(cache: Path, name: str) -> Path:
    for root in (*Path(__file__).resolve().parents, Path.cwd(), *Path.cwd().parents):
        manifest = root / "rust/Cargo.toml"
        if (root / f"rust/crates/{PACKAGE}-ffi/Cargo.toml").is_file() and manifest.is_file():
            break
    else:
        raise FileNotFoundError("Building from source requires an ALLBlue source checkout")
    cargo = shutil.which("cargo")
    if cargo is None:
        raise FileNotFoundError("Install the Rust toolchain and put cargo on PATH")
    reference = _reference()
    target = cache.resolve() / "from-source" / VERSION / reference.host_target()
    with reference.locked(cache / ".lock"):
        subprocess.run([cargo, "build", "--manifest-path", str(manifest), "--offline",
                        "--profile", "release-ffi", "-p", PACKAGE + "-ffi",
                        "--target-dir", str(target)], check=True,
                       env=dict(os.environ, CARGO_BUILD_JOBS="4"))
    return _from_directory(target / "release-ffi", name)


def resolve() -> Path:
    member = _member()
    if directory := os.environ.get("ALLBLUE_LIB_DIR"):
        return _from_directory(Path(directory), member.name)
    reference = _reference()
    cache = Path(reference.cache_dir())
    if os.environ.get("ALLBLUE_BUILD_FROM_SOURCE", "").lower() in {"1", "true"}:
        return _from_source(cache, member.name)
    bundled = Path(__file__).with_name("_libs") / member.name
    if bundled.is_file():
        return bundled
    target: str = reference.host_target()
    dest = cache / f"v{VERSION}" / PACKAGE / target
    if reference.verified(dest, member):
        return dest / member
    asset = reference.asset_name(PACKAGE, VERSION, target)
    pins: dict[str, str] = import_module(f"{MODULE}._native_hashes").NATIVE_HASHES
    if asset not in pins and os.environ.get("ALLBLUE_OFFLINE") != "1":
        raise ValueError(f"No release SHA-256 pin for {asset}")
    return Path(reference.resolve(VERSION, PACKAGE, target, pins.get(asset)))


@lru_cache(maxsize=1)
def native_path() -> Path:
    """Pin one resolved library for both the CFFI and ctypes handles."""
    return resolve()


@lru_cache(maxsize=1)
def native() -> Any:
    ffi = import_module(f"{MODULE}._cdefs").ffi
    library = ffi.dlopen(str(native_path()))
    if library.allblue_abi_version() != 1:
        raise OSError("Unsupported ALLBlue ABI version")
    return library


def get_build_hook() -> Any:
    from hatchling.builders.hooks.plugin.interface import BuildHookInterface

    class NativeBuild(BuildHookInterface[Any]):
        def initialize(self, version: str, build_data: dict[str, Any]) -> None:
            included = build_data["force_include"]
            root = Path(self.root)
            license_file = root / "LICENSE"
            if not license_file.is_file():
                license_file = root.parents[1] / "LICENSE"
            if self.target_name == "sdist":
                included[str(license_file)] = "LICENSE"
                included[str(_reference_path())] = f"src/{MODULE}/_release.py"
                return
            included[str(license_file)] = f"{MODULE}/LICENSE"
            included[str(_reference_path())] = f"{MODULE}/_release.py"
            platform_tag = os.environ.get("ALLBLUE_WHEEL_TAG")
            directory = os.environ.get("ALLBLUE_LIB_DIR")
            filename = os.environ.get("ALLBLUE_LIB_FILENAME")
            if platform_tag and not re.fullmatch(r"[a-z0-9]+(?:_[a-z0-9]+)*", platform_tag):
                raise ValueError(f"Invalid wheel platform tag: {platform_tag}")
            if platform_tag and not directory:
                raise ValueError("ALLBLUE_WHEEL_TAG requires ALLBLUE_LIB_DIR")
            if filename:
                if not directory or filename in (".", "..") or "/" in filename or "\\" in filename:
                    raise ValueError("ALLBLUE_LIB_FILENAME must name a file in ALLBLUE_LIB_DIR")
                library = Path(directory).resolve() / filename
                if not library.is_file():
                    raise FileNotFoundError(library)
            else:
                filename = _member().name
                sys.path.insert(0, str(root / "src"))
                try:
                    library = resolve()
                finally:
                    sys.path.pop(0)
            if not platform_tag:
                platform_tag = sysconfig.get_platform().replace("-", "_").replace(".", "_")
            build_data["tag"] = f"py3-none-{platform_tag}"
            build_data["pure_python"] = False
            included[str(library)] = f"{MODULE}/_libs/{filename}"

    return NativeBuild
