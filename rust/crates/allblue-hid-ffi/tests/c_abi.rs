//! Compile and run the public HID ABI against both library formats.
#![cfg(unix)]
use std::path::Path;
use std::process::Command;

fn run(command: &mut Command) {
    let output = command
        .output()
        .unwrap_or_else(|e| panic!("{command:?}: {e}"));
    assert!(
        output.status.success(),
        "{command:?}: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn c11_custom_reports() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let target = tmp
        .parent()
        .unwrap_or_else(|| panic!("missing build directory"));
    run(Command::new(env!("CARGO"))
        .env("CARGO_BUILD_JOBS", "4")
        .current_dir(crate_dir)
        .args(["build", "--offline", "--lib", "--target-dir"])
        .arg(target));
    let libs = target.join("debug");
    std::fs::create_dir_all(tmp).unwrap_or_else(|e| panic!("test directory: {e}"));
    for archive in [true, false] {
        let bin = tmp.join(format!("hid-loopback-{}-{archive}", std::process::id()));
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
        .arg(crate_dir.join("tests/loopback.c"));
        if archive {
            cc.arg(libs.join("liballblue_hid_ffi.a"));
            #[cfg(target_os = "linux")]
            cc.args(["-ldl", "-lm"]);
            #[cfg(target_os = "macos")]
            cc.args([
                "-framework",
                "IOKit",
                "-framework",
                "CoreFoundation",
                "-lobjc",
            ]);
        } else {
            cc.arg("-L").arg(&libs).arg("-lallblue_hid_ffi");
        }
        run(cc.arg("-o").arg(&bin));
        run(Command::new(&bin)
            .env("LD_LIBRARY_PATH", &libs)
            .env("DYLD_LIBRARY_PATH", &libs));
        std::fs::remove_file(bin).unwrap_or_else(|e| panic!("test cleanup: {e}"));
    }
}
