const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});
    const dir = b.option([]const u8, "allblue-lib-dir", "Directory containing the native libraries") orelse b.graph.env_map.get("ALLBLUE_LIB_DIR");
    const from_source = b.option(bool, "build-from-source", "Build the host native libraries with Cargo") orelse
        std.mem.eql(u8, b.graph.env_map.get("ALLBLUE_BUILD_FROM_SOURCE") orelse "", "1");
    var built: ?std.Build.LazyPath = null;
    if (dir == null and from_source) {
        if (target.result.os.tag != b.graph.host.result.os.tag or target.result.cpu.arch != b.graph.host.result.cpu.arch or target.result.abi != b.graph.host.result.abi)
            @panic("Source builds use the host target. Supply target libraries with -Dallblue-lib-dir for cross-compilation.");
        const cargo = b.addSystemCommand(&.{ "cargo", "build", "--manifest-path" });
        cargo.addFileArg(b.path("../rust/Cargo.toml"));
        cargo.addArgs(&.{ "-p", "allblue-ffi", "-p", "allblue-hid-ffi", "--profile", "release-ffi", "--target-dir" });
        cargo.setEnvironmentVariable("CARGO_BUILD_JOBS", "4");
        cargo.has_side_effects = true;
        built = cargo.addOutputDirectoryArg("native").path(b, "release-ffi");
    }

    const tests = b.step("test", "Run SDK tests against the native ABI");
    const snapshots = b.createModule(.{ .root_source_file = b.path("tests/snapshots.zig"), .target = target, .optimize = optimize });
    tests.dependOn(&b.addRunArtifact(b.addTest(.{ .root_module = snapshots })).step);
    inline for (.{ "allblue", "allblue_hid" }, .{ "src/root.zig", "src/hid/root.zig" }) |name, root| {
        const mod = b.addModule(name, .{ .root_source_file = b.path(root), .target = target, .optimize = optimize, .link_libc = true });
        mod.addIncludePath(b.path("../c/include"));
        // Supply deterministic C discovery functions in the allocation-failure suite.
        const fixture = b.createModule(.{ .root_source_file = b.path(root), .target = target, .optimize = optimize, .link_libc = true });
        fixture.addIncludePath(b.path("../c/include"));
        snapshots.addImport(name, fixture);
        if (dir) |override| {
            const absolute = std.fs.cwd().realpathAlloc(b.allocator, override) catch @panic("Cannot open the native library directory");
            const lib_dir: std.Build.LazyPath = .{ .cwd_relative = absolute };
            mod.addIncludePath(lib_dir.path(b, "../include"));
            linkLocal(b, mod, lib_dir, absolute, name, target.result);
        } else if (built) |lib_dir| {
            link(b, mod, lib_dir, name ++ "_ffi", target.result);
        } else {
            const fetch = b.addSystemCommand(&.{ "python3", "-B", "-c", resolve_release });
            fetch.addFileArg(b.path("../scripts/allblue_resolver.py"));
            fetch.setEnvironmentVariable("ALLBLUE_BUILD_FROM_SOURCE", "0");
            fetch.addFileArg(b.path("build.zig.zon"));
            fetch.addArgs(&.{ if (std.mem.eql(u8, name, "allblue")) "allblue" else "allblue-hid", releaseTarget(b, target.result) });
            const release = fetch.addOutputDirectoryArg(name);
            mod.addIncludePath(release.path(b, "include"));
            link(b, mod, release.path(b, "lib"), name, target.result);
        }
        const suite = b.createModule(.{ .root_source_file = b.path("tests/" ++ name ++ ".zig"), .target = target, .optimize = optimize });
        suite.addImport(name, mod);
        const run = b.addRunArtifact(b.addTest(.{ .root_module = suite }));
        tests.dependOn(&run.step);
    }
}

fn linkLocal(b: *std.Build, mod: *std.Build.Module, dir: std.Build.LazyPath, absolute: []const u8, comptime name: []const u8, target: std.Target) void {
    const cargo_name = name ++ "_ffi";
    const cargo_file = if (target.os.tag == .windows and target.abi == .msvc)
        cargo_name ++ ".dll.lib"
    else
        b.fmt("{s}{s}{s}", .{ target.libPrefix(), cargo_name, target.dynamicLibSuffix() });
    const native = std.fs.cwd().access(b.pathJoin(&.{ absolute, cargo_file }), .{});
    link(b, mod, dir, if (native) |_| cargo_name else |_| name, target);
}

fn link(b: *std.Build, mod: *std.Build.Module, dir: std.Build.LazyPath, name: []const u8, target: std.Target) void {
    if (target.os.tag == .windows and target.abi == .msvc) {
        mod.addObjectFile(dir.path(b, b.fmt("{s}.dll.lib", .{name})));
    } else {
        mod.addLibraryPath(dir);
        mod.linkSystemLibrary(name, .{ .use_pkg_config = .no });
        mod.addRPath(dir);
    }
}

fn releaseTarget(b: *std.Build, target: std.Target) []const u8 {
    const arch = switch (target.cpu.arch) {
        .x86 => "i686",
        .arm => "armv7",
        else => @tagName(target.cpu.arch),
    };
    return switch (target.os.tag) {
        .macos => "macos-universal",
        .windows => b.fmt("windows-{s}", .{arch}),
        .linux => b.fmt("linux-{s}-{s}", .{ arch, @tagName(target.abi) }),
        else => @tagName(target.os.tag),
    };
}

// Release pins are archive SHA-256 values. The shared resolver validates and
// extracts each package under a lock and reuses its verified offline cache.
const resolve_release =
    \\import pathlib, re, shutil, sys
    \\script, manifest, package, target, out = sys.argv[1:]
    \\sys.path.insert(0, str(pathlib.Path(script).parent))
    \\import allblue_resolver as resolver
    \\text = pathlib.Path(manifest).read_text("ascii")
    \\version = re.search(r'\.version\s*=\s*"([^"]+)"', text)[1]
    \\pins = dict(re.findall(r'\.@"([^"]+)"\s*=\s*"([0-9a-f]{64})"', text))
    \\asset = resolver.asset_name(package, version, target)
    \\if asset not in pins:
    \\    sys.exit(f"No release pin for {asset}. Supply -Dallblue-lib-dir or -Dbuild-from-source=true.")
    \\library = resolver.resolve(version, package, target, pins[asset])
    \\root = library.parent.parent
    \\for directory in ("lib", "include", "bin"):
    \\    if (root / directory).is_dir():
    \\        shutil.copytree(root / directory, pathlib.Path(out) / directory, dirs_exist_ok=True)
;
