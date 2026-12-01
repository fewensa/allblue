//! Exercise the public C header against the static and shared libraries.
#![cfg(unix)]
use std::path::Path;
use std::process::Command;

fn run(command: &mut Command) {
    let output = command
        .output()
        .unwrap_or_else(|e| panic!("{command:?}: {e}"));
    assert!(
        output.status.success(),
        "{command:?}: {}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn c11_loopback() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let target = tmp
        .parent()
        .unwrap_or_else(|| panic!("missing target directory"));
    let features = [
        ("ble", cfg!(feature = "ble")),
        ("classic", cfg!(feature = "classic")),
        ("usb", cfg!(feature = "usb")),
        ("serial", cfg!(feature = "serial")),
    ]
    .into_iter()
    .filter_map(|(name, on)| on.then_some(name))
    .collect::<Vec<_>>()
    .join(",");
    // Ask Cargo to stage the two linkable artifacts at its public build output paths.
    run(Command::new(env!("CARGO"))
        .current_dir(crate_dir)
        .args([
            "build",
            "--offline",
            "--lib",
            "--features",
            &features,
            "--target-dir",
        ])
        .arg(target));
    let lib = target.join("debug");
    let bin = tmp.join(format!("c11-loopback-{}", std::process::id()));
    std::fs::create_dir_all(tmp).unwrap_or_else(|e| panic!("test directory: {e}"));
    for archive in [true, false] {
        let mut cc = Command::new("cc");
        cc.args([
            "-std=c11",
            "-Wall",
            "-Wextra",
            "-Wpedantic",
            "-Werror",
            "-pthread",
            "-I",
        ])
        .arg(crate_dir.join("../../../c/include"))
        .arg(crate_dir.join("tests/loopback.c"))
        .arg(crate_dir.join("tests/parser_drain.c"));
        if archive {
            cc.arg(lib.join("liballblue_ffi.a")).args(["-ldl", "-lm"]);
        } else {
            cc.arg("-L").arg(&lib).arg("-lallblue_ffi");
        }
        run(cc.arg("-o").arg(&bin));
        run(Command::new(&bin)
            .env("LD_LIBRARY_PATH", &lib)
            .env("DYLD_LIBRARY_PATH", &lib));
    }
    std::fs::remove_file(bin).unwrap_or_else(|e| panic!("test cleanup: {e}"));
}
