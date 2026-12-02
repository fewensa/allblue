#!/usr/bin/env python3
"""Exercise the reference resolver against a real host library and a counted HTTP mirror."""
import argparse
from contextlib import contextmanager, ExitStack
import ctypes as c
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import importlib.util
import io
import json
import multiprocessing
import os
from pathlib import Path
import shutil
import socket
import stat
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
from unittest.mock import patch
import zipfile

import allblue_resolver as resolver


VERSION = "0.1.0"
PKG = "allblue"
TARGET = resolver.host_target()
ASSET = resolver.asset_name(PKG, VERSION, TARGET)
PREFIX = "/enterprise-mirror/releases"


def loopback(path):
    lib = c.CDLL(str(path))
    ptr, size, status = c.c_void_p, c.c_size_t, c.c_int32
    bind = c.CFUNCTYPE(None, ptr, ptr)
    mtu = c.CFUNCTYPE(size, ptr)
    ready = c.CFUNCTYPE(c.c_uint8, ptr)
    write = c.CFUNCTYPE(status, ptr, ptr, size, c.POINTER(size))

    class Driver(c.Structure):
        _fields_ = [("struct_size", c.c_uint32), ("ctx", ptr), ("bind", bind), ("mtu", mtu),
                    ("ready", ready), ("write", write), ("close", ptr), ("destroy", ptr)]

    def function(name, result, *args):
        fn = getattr(lib, "allblue_" + name)
        fn.restype, fn.argtypes = result, args
        return fn

    last_error = function("last_error_message", c.c_char_p)
    push = function("custom_sink_push_data", None, ptr, ptr, size)
    open_custom = function("open_custom", status, c.POINTER(Driver), size, status, c.POINTER(ptr))
    send = function("channel_write", status, ptr, ptr, size, status)
    receive = function("channel_read_exact", status, ptr, ptr, size, c.c_uint32)
    free = function("channel_free", None, ptr)
    free_sink = function("custom_sink_free", None, ptr)
    sink = ptr()
    channel = ptr()

    def echo(_, data, length, written):
        push(sink, data, length)
        written[0] = length
        return 0

    table = Driver(c.sizeof(Driver), None, bind(lambda _, p: setattr(sink, "value", p)),
                   mtu(lambda _: 64), ready(lambda _: 1), write(echo), None, None)
    payload = b"ALLBlue loopback"
    output = c.create_string_buffer(len(payload))
    try:
        assert open_custom(c.byref(table), 128, 1, c.byref(channel)) == 0, last_error()
        assert send(channel, payload, len(payload), 1) == 0, last_error()
        assert receive(channel, output, len(payload), 500) == 0, last_error()
        assert output.raw == payload
    finally:
        if channel:
            free(channel)
        if sink:
            free_sink(sink)


def build_archive(archive):
    root = resolver.ROOT
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR", root / "rust/target")).resolve()
    output = resolver.build_ffi(target_dir, offline=True)
    layout, _ = resolver.layout(PKG, TARGET)
    shared = Path(layout["shared_lib"])
    files = {layout["shared_lib"]: output / shared.name.replace(".", "_ffi.", 1),
             "include/allblue/allblue.h": root / "c/include/allblue/allblue.h"}
    if os.name == "nt":
        files[layout["static_lib"]] = output / "allblue_ffi.lib"
        files[layout["import_lib"]] = output / "allblue_ffi.dll.lib"
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as writer:
            for name, path in files.items():
                writer.write(path, name)
    else:
        files[layout["static_lib"]] = output / "liballblue.a"
        with tarfile.open(archive, "w:gz") as writer:
            for name, path in files.items():
                writer.add(path, name)


@contextmanager
def mirror(archive):
    routes = []
    route_lock = threading.Lock()

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            with route_lock:
                routes.append(self.path)
            if self.path not in (f"/v{VERSION}/{ASSET}", f"{PREFIX}/v{VERSION}/{ASSET}"):
                self.send_error(404)
                return
            time.sleep(0.1)
            self.send_response(200)
            self.send_header("Content-Length", str(archive.stat().st_size))
            self.end_headers()
            with archive.open("rb") as reader:
                shutil.copyfileobj(reader, self.wfile)

        def log_message(self, fmt, *args):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        try:
            yield f"http://127.0.0.1:{server.server_port}", routes
        finally:
            server.shutdown()
            thread.join()


@contextmanager
def no_network():
    with ExitStack() as stack:
        mocks = [stack.enter_context(patch.object(owner, name, side_effect=AssertionError(name)))
                 for owner, name in [(socket, "getaddrinfo"), (socket.socket, "connect")]]
        yield
        for mock in mocks:
            mock.assert_not_called()


def resolve(pin):
    return resolver.resolve(VERSION, PKG, TARGET, pin)


def worker(pin, barrier):
    barrier.wait(timeout=60)
    loopback(resolve(pin))


def cold_cache(pin):
    context = multiprocessing.get_context("spawn")
    barrier = context.Barrier(16)
    workers = [context.Process(target=worker, args=(pin, barrier)) for _ in range(16)]
    try:
        for process in workers:
            process.start()
        deadline = time.monotonic() + 90
        for process in workers:
            process.join(max(0, deadline - time.monotonic()))
        assert all(p.exitcode == 0 for p in workers), [p.exitcode for p in workers]
    finally:
        for process in workers:
            if process.is_alive():
                process.kill()
                process.join()


def expect_error(error, action):
    try:
        action()
    except error as exc:
        return str(exc)
    raise AssertionError(f"Expected {error.__name__}")


def smoke(path):
    # A short-lived process also releases the DLL file handle on Windows.
    subprocess.run([sys.executable, __file__, "--smoke", str(path)], check=True)


def exercise(root, archive, pin, url, routes):
    cache = root / "cache"
    os.environ.update(ALLBLUE_CACHE_DIR=str(cache), ALLBLUE_MIRROR_URL=url)
    with archive.open("r+b") as data:
        original = data.read(1)
        data.seek(0)
        data.write(bytes([original[0] ^ 1]))
    with patch.object(resolver, "inspect_archive", side_effect=AssertionError("premature extraction")):
        expect_error(resolver.ChecksumMismatchError, lambda: resolve(pin))
    assert not list((cache / "staging").iterdir()) and not (cache / f"v{VERSION}").exists()
    assert routes == [f"/v{VERSION}/{ASSET}"]
    with archive.open("r+b") as data:
        data.write(original)
    print("1. One-byte corruption rejected before extraction; staging is empty.", flush=True)

    routes.clear()
    cold_cache(pin)
    assert routes == [f"/v{VERSION}/{ASSET}"], routes
    print("2. All 16 processes passed native loopback; downloads == 1.", flush=True)

    os.environ.update(ALLBLUE_OFFLINE="1", ALLBLUE_MIRROR_URL="http://127.0.0.1:9")
    with no_network():
        with patch.object(resolver, "locked", side_effect=AssertionError("warm cache took a lock")):
            start = time.perf_counter()
            library = resolve(pin)
            elapsed = time.perf_counter() - start
        assert elapsed < 0.050, elapsed
        smoke(library)
        with patch.dict(os.environ, {"ALLBLUE_LIB_DIR": str(library.parent), "ALLBLUE_BUILD_FROM_SOURCE": "1"}):
            assert resolve(pin) == library
            os.environ["ALLBLUE_LIB_DIR"] = str(root / "absent")
            expect_error(FileNotFoundError, lambda: resolve(pin))
        os.environ["ALLBLUE_CACHE_DIR"] = str(root / "empty")
        expect_error(resolver.OfflineCacheMissError, lambda: resolve(pin))
    print(f"3. Offline warm hit in {elapsed * 1000:.2f} ms; cold miss; zero network calls.", flush=True)

    os.environ.update(ALLBLUE_OFFLINE="0", ALLBLUE_MIRROR_URL=url + PREFIX)
    routes.clear()
    smoke(resolve(pin))
    assert routes == [f"{PREFIX}/v{VERSION}/{ASSET}"], routes
    print("4. Custom mirror prefix fetched and passed native loopback.", flush=True)

    os.environ.update(ALLBLUE_BUILD_FROM_SOURCE="1", ALLBLUE_OFFLINE="1",
                      ALLBLUE_MIRROR_URL="http://127.0.0.1:9", ALLBLUE_CACHE_DIR=str(root / "source"))
    with no_network():
        source = resolve(pin)
        assert source.parent == root / "source/from-source" / VERSION / TARGET
        smoke(source)
        with patch.dict(os.environ, {"PATH": ""}):
            message = expect_error(RuntimeError, lambda: resolve(pin))
            assert "cargo" in message and "PATH" in message, message
    assert routes == [f"{PREFIX}/v{VERSION}/{ASSET}"]
    print("5. Offline Cargo build passed native loopback; missing cargo diagnosed.", flush=True)


def synthetic_archive(path, names, link=None):
    if path.name.endswith(".tar.gz"):
        with tarfile.open(path, "w:gz") as writer:
            for name in names:
                member = tarfile.TarInfo(name)
                member.size = 1
                writer.addfile(member, io.BytesIO(b"x"))
            if link:
                member = tarfile.TarInfo("alias")
                member.type, member.linkname = tarfile.SYMTYPE, link
                writer.addfile(member)
    else:
        with zipfile.ZipFile(path, "w") as writer:
            for name in names:
                writer.writestr(name, b"x")
            if link:
                member = zipfile.ZipInfo("alias")
                member.create_system = 3
                member.external_attr = (stat.S_IFLNK | 0o777) << 16
                writer.writestr(member, link)


def cli(script, *args, error=None):
    result = subprocess.run([sys.executable, resolver.ROOT / "scripts" / script, *args],
                            text=True, capture_output=True)
    if error is None:
        assert result.returncode == 0, result.stderr
        return result.stdout
    assert result.returncode != 0 and error in result.stderr, result.stderr
    return result.stderr


def manifests(dist):
    dist.mkdir()
    args = ["--version", VERSION, "--dist-dir", dist, "--commit", "0123456789abcdef" * 2 + "01234567",
            "--published-at", "2026-12-01T00:00:00Z"]
    script = "gen-manifest.py"
    for target in ("linux-x86_64-gnu", "windows-x86_64"):
        archive = dist / resolver.asset_name(PKG, VERSION, target)
        _, required = resolver.layout(PKG, target)
        for bad_name in ("../escape", "/absolute"):
            synthetic_archive(archive, [*required, bad_name])
            cli(script, *args, error="Unsafe archive path")
        synthetic_archive(archive, required, link="../outside")
        cli(script, *args, error="Unsafe archive path")
        synthetic_archive(archive, required[:-1])
        cli(script, *args, error="Missing payload")
        synthetic_archive(archive, required)
        cli(script, *args)
        cli(script, *args, "--require-complete-matrix", error="Incomplete release matrix")

    expected = {}
    for pkg in resolver.PACKAGES:
        for target in resolver.SUFFIXES:
            if (pkg, target) == ("allblue-hid", "wasm32"):
                continue
            asset = resolver.asset_name(pkg, VERSION, target)
            fields, names = resolver.layout(pkg, target)
            if target == "apple-xcframework":
                names.append(fields["xcframework"] + "/PrivacyInfo.xcprivacy")
            synthetic_archive(dist / asset, names)
            expected[asset] = resolver.sha256(dist / asset)
    cli(script, *args, "--require-complete-matrix")
    manifest = dist / "manifest.json"
    first = manifest.read_bytes()
    cli(script, *args, "--require-complete-matrix")
    assert manifest.read_bytes() == first
    metadata = json.loads(first)
    assert metadata["schema_version"] == metadata["abi_version"] == 1
    assert metadata["published_at"] == "2026-12-01T00:00:00Z"
    assert metadata["tag"] == "v0.1.0"
    assert len(expected) == 19
    actual = {}
    for package in metadata["packages"].values():
        for entry in package["targets"].values():
            name = entry["asset"]
            assert entry["size_bytes"] == (dist / name).stat().st_size
            actual[name] = entry["sha256"]
    assert actual == expected
    assert (dist / "SHA256SUMS.txt").read_bytes() == "".join(
        f"{expected[name]}  {name}\n" for name in sorted(expected)).encode()
    if shutil.which("shasum"):
        subprocess.run(["shasum", "-a", "256", "-c", "SHA256SUMS.txt"], cwd=dist,
                       stdout=subprocess.DEVNULL, check=True)
    if shutil.which("sha256sum"):
        subprocess.run(["sha256sum", "-c", "SHA256SUMS.txt"], cwd=dist,
                       stdout=subprocess.DEVNULL, check=True)
    print("Manifest: 19 assets verified; ZIP and tar traversal, absolute paths and escaping links rejected.")
    return manifest


def sdk_pins(root, manifest):
    expected = [
        "c/cmake/ALLBlueHashes.cmake", "dart/packages/allblue_core/lib/src/hook/native_hashes.dart",
        "go/internal/nativefetch/hashes.go", "python/allblue/src/allblue/_native_hashes.py",
        "ts/packages/node/src/native_hashes.ts",
        "jvm/allblue-jni/src/main/resources/io/allblue/native-hashes.properties", "zig/build.zig.zon",
        "dotnet/eng/NativeArtifactHashes.props", "swift/Package.swift",
    ]
    assert (resolver.ROOT / "Package.swift").read_bytes() == (resolver.ROOT / "swift/Package.swift").read_bytes()
    optional = ["dart/packages/allblue_hid/lib/src/hook/native_hashes.dart",
                "python/allblue-hid/src/allblue_hid/_native_hashes.py",
                "ts/packages/hid/src/native_hashes.ts", "dotnet/src/ALLBlue/Resolver/NativeHashes.g.cs"]
    args = ["--repo-root", root, "--manifest", manifest]
    script = "sync-sdk-hashes.py"
    root.mkdir()
    cli(script, *args)
    cli(script, *args, "--check")
    assert not list(root.iterdir())
    cli(script, *args, "--create-missing", "--check", error="Hash pin drift")
    assert not list(root.iterdir())
    for name in expected:
        (root / name.split("/")[0]).mkdir()
    cli(script, *args)
    assert all((root / name).is_file() for name in expected)
    assert not any((root / name).exists() for name in optional)
    expected.append("Package.swift")
    cli(script, *args, "--create-missing")
    cli(script, *args, "--check")
    for name in ["Package.swift", "swift/Package.swift", "zig/build.zig.zon"]:
        with (root / name).open("a") as out:
            out.write("// Preserve SDK declarations outside the generated block.\n")
    digests = json.loads(manifest.read_bytes())["packages"]
    for name in expected + optional:
        path = root / name
        before = path.read_bytes()
        pkg = "allblue-hid" if any(k in name for k in ("allblue_hid", "allblue-hid", "packages/hid")) else PKG
        pin = digests[pkg]["targets"]["apple-xcframework"]["sha256"].encode()
        assert pin in before and before.isascii() and len(before.splitlines()) < 120, name
        if path.suffix == ".dart":
            assert b'"' not in before, name
            lines = before.decode().splitlines()
            for entry in digests[pkg]["targets"].values():
                assert f"  '{entry['asset']}': '{entry['sha256']}'," in lines, name
        changed = before.replace(pin, b"0" * 64)
        path.write_bytes(changed)
        assert str(path) in cli(script, *args, "--check", error="Hash pin drift")
        assert path.read_bytes() == changed
        cli(script, *args)
        assert path.read_bytes() == before
    cli(script, *args, "--check")
    print("SDK pins: SDK and companion files passed read-only drift and repair checks.")


def release_promotion(repo, dist_dir):
    spec = importlib.util.spec_from_file_location("sync_sdk_hashes", resolver.ROOT / "scripts/sync-sdk-hashes.py")
    sync_mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(sync_mod)

    repo.mkdir()
    for rel, content in [
        ("rust/Cargo.toml", f'[workspace.package]\nversion = "{VERSION}"\n'),
        ("rust/crates/allblue-core/src/lib.rs", "// baseline\n"),
        ("go/allblue.go", "package allblue\n"),
        ("README.md", "# ALLBlue\n"),
        ("CHANGELOG.md", "# Changelog\n"),
    ]:
        target = repo / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(content, encoding="utf-8")
    for _, rel, _ in sync_mod.OUTPUTS:
        target = repo / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(sync_mod.render(target, [], f"{resolver.MIRROR}/v{VERSION}"), encoding="utf-8")

    script = "prepare-release.py"
    cli(script, "--repo-root", repo, "--check-populated", "--version", VERSION, error="Incomplete SDK hash pins")
    cli(script, "--repo-root", repo, "--check-populated", error="Incomplete SDK hash pins")

    def git(*args):
        return subprocess.check_output(
            ["git", "-C", str(repo), "-c", "user.name=Test", "-c", "user.email=test@example.com",
             "-c", "commit.gpgsign=false", *args],
            text=True,
        ).strip()

    git("init")
    git("add", "-A")
    git("commit", "-m", "chore: baseline")
    c1 = git("rev-parse", "HEAD")
    cli(script, "--repo-root", repo, "--verify-promotion-diff", f"{c1}..{c1}")

    bad_dist = repo.parent / "bad-dist"
    shutil.copytree(dist_dir, bad_dist)
    (bad_dist / "SHA256SUMS.txt").write_text("0" * 64 + "  tampered.tar.gz\n", encoding="utf-8")
    cli(script, "--repo-root", repo, "--dist-dir", bad_dist, error="SHA256SUMS.txt")

    output = cli(script, "--repo-root", repo, "--dist-dir", dist_dir)
    assert f"Prepared {len(sync_mod.OUTPUTS)} SDK hash-pin files for v{VERSION}" in output, output
    assert "0123456789abcdef0123456789abcdef01234567" in output, output
    cli(script, "--repo-root", repo, "--check-populated", "--version", VERSION)
    cli(script, "--repo-root", repo, "--check-populated", "--version", "0.2.0", error="Incomplete SDK hash pins")

    manifest = json.loads((dist_dir / "manifest.json").read_bytes())
    xcf_hash = manifest["packages"]["allblue"]["targets"]["apple-xcframework"]["sha256"]
    for name in ("Package.swift", "swift/Package.swift"):
        swift_pkg = repo / name
        original = swift_pkg.read_text(encoding="utf-8")
        swift_pkg.write_text(original.replace(xcf_hash, "0" * 64), encoding="utf-8")
        cli(script, "--repo-root", repo, "--check-populated", "--version", VERSION, error=name)
        swift_pkg.write_text(original, encoding="utf-8")
    cli(script, "--repo-root", repo, "--check-populated", "--version", VERSION)

    (repo / "README.md").write_text("# ALLBlue\nRelease v0.1.0\n", encoding="utf-8")
    (repo / "CHANGELOG.md").write_text("# Changelog\n- v0.1.0\n", encoding="utf-8")
    git("add", "-A")
    git("commit", "-m", "chore(release): sync SDK SHA-256 pins for v0.1.0")
    c2 = git("rev-parse", "HEAD")
    cli(script, "--repo-root", repo, "--verify-promotion-diff", f"{c1}..{c2}")

    (repo / "rust/crates/allblue-core/src/lib.rs").write_text("// modified\n", encoding="utf-8")
    git("add", "-A")
    git("commit", "-m", "fix(core): mutate rust source")
    c3 = git("rev-parse", "HEAD")
    cli(script, "--repo-root", repo, "--verify-promotion-diff", f"{c1}..{c3}",
        error="rust/crates/allblue-core/src/lib.rs")

    git("reset", "--hard", c2)
    (repo / "go/allblue.go").write_text("package allblue\n// modified\n", encoding="utf-8")
    git("add", "-A")
    git("commit", "-m", "fix(go): mutate sdk source")
    c4 = git("rev-parse", "HEAD")
    cli(script, "--repo-root", repo, "--verify-promotion-diff", f"{c1}..{c4}", error="go/allblue.go")
    print("Release promotion: check-populated gate, dist-dir sync, and promotion-diff allowlist verified.")


def main():
    if not __debug__:
        sys.exit("Run the verification suite without Python optimization so assertions are enabled.")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dist-dir", type=Path, help="Reuse a staged host release archive")
    parser.add_argument("--smoke", type=Path, help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.smoke:
        loopback(args.smoke)
        return
    with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ):
        for key in list(os.environ):
            if key.startswith("ALLBLUE_"):
                del os.environ[key]
        root = Path(tmp)
        dist_dir = root / "dist"
        manifest = manifests(dist_dir)
        sdk_pins(root / "sdks", manifest)
        release_promotion(root / "promotion", dist_dir)
        archive = root / ASSET
        if args.dist_dir:
            shutil.copyfile(args.dist_dir / ASSET, archive)
        else:
            build_archive(archive)
        if args.dist_dir and (args.dist_dir / "manifest.json").is_file():
            manifest = json.loads((args.dist_dir / "manifest.json").read_bytes())
            pin = manifest["packages"][PKG]["targets"][TARGET]["sha256"]
        else:
            pin = resolver.sha256(archive)
        with mirror(archive) as (url, routes):
            exercise(root, archive, pin, url, routes)


if __name__ == "__main__":
    main()
