//! Exercise the public C header against the static and shared libraries.
#![cfg(unix)]
use std::path::Path;
use std::process::{Command, Output};

fn run(command: &mut Command) -> Output {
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
    output
}

#[test]
fn c11_loopback() -> Result<(), Box<dyn std::error::Error>> {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let target = tmp
        .parent()
        .unwrap_or_else(|| panic!("missing target directory"));
    let features = [
        ("ble", cfg!(feature = "ble")),
        ("classic", cfg!(feature = "classic")),
        ("usb", cfg!(feature = "usb")),
        ("libusb", cfg!(feature = "libusb")),
        ("serial", cfg!(feature = "serial")),
        ("net", cfg!(feature = "net")),
    ]
    .into_iter()
    .filter_map(|(name, on)| on.then_some(name))
    .collect::<Vec<_>>()
    .join(",");
    // Ask Cargo to stage the two linkable artifacts at its public build output paths.
    let build = run(Command::new(env!("CARGO"))
        .current_dir(crate_dir)
        .env("CARGO_TERM_COLOR", "never")
        .args([
            "rustc",
            "--color=never",
            "--offline",
            "--no-default-features",
            "--lib",
            "--features",
            &features,
            "--target-dir",
        ])
        .arg(target)
        .args(["--", "--print=native-static-libs"]));
    let diagnostics = String::from_utf8_lossy(&build.stderr);
    let native_libs = diagnostics
        .lines()
        .find_map(|line| line.strip_prefix("note: native-static-libs: "))
        .unwrap_or_else(|| panic!("missing static link flags: {diagnostics}"));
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
        .arg(crate_dir.join("tests/parser_drain.c"))
        .arg(crate_dir.join("tests/native.c"))
        .arg(crate_dir.join("tests/wifi_state.c"));
        for name in features.split(',').filter(|s| !s.is_empty()) {
            cc.arg(format!("-DHAS_{}=1", name.to_ascii_uppercase()));
        }
        if archive {
            cc.arg(lib.join("liballblue.a"))
                .args(native_libs.split_whitespace());
        } else {
            cc.arg("-L").arg(&lib).arg("-lallblue");
        }
        #[cfg(target_os = "linux")]
        cc.arg("-lutil");
        run(cc.arg("-o").arg(&bin));
        let mut consumer = Command::new(&bin);
        consumer
            .env("LD_LIBRARY_PATH", &lib)
            .env("DYLD_LIBRARY_PATH", &lib);
        #[cfg(target_os = "linux")]
        let fixture = if cfg!(feature = "net") {
            use std::{fs, os::unix::fs::PermissionsExt};
            let fixture = bin.with_extension(if archive { "static" } else { "shared" });
            fs::create_dir_all(&fixture)?;
            let nmcli = fixture.join("nmcli");
            fs::write(
                &nmcli,
                include_bytes!("../../allblue-net/tests/fixtures/nmcli.sh"),
            )?;
            fs::set_permissions(nmcli, fs::Permissions::from_mode(0o700))?;
            consumer.env("ALLBLUE_WIFI_STATE_FIXTURE", &fixture).env(
                "PATH",
                std::env::join_paths([
                    fixture.as_path(),
                    Path::new("/usr/bin"),
                    Path::new("/bin"),
                ])?,
            );
            Some(fixture)
        } else {
            None
        };
        run(&mut consumer);
        #[cfg(target_os = "linux")]
        if let Some(fixture) = fixture {
            std::fs::remove_dir_all(fixture)?;
        }
    }
    std::fs::remove_file(bin).unwrap_or_else(|e| panic!("test cleanup: {e}"));
    Ok(())
}
