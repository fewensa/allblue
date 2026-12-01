package nativefetch

import (
	"context"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
)

func run(ctx context.Context, command string, args ...string) error {
	cmd := exec.CommandContext(ctx, command, args...)
	cmd.Env = append(os.Environ(), "CARGO_BUILD_JOBS=4")
	cmd.Stdout = os.Stderr
	cmd.Stderr = os.Stderr
	return cmd.Run()
}

func (cfg Config) build(ctx context.Context, a artifact) (string, error) {
	dst := filepath.Join(cfg.Cache, "from-source", Version, a.target, a.name)
	err := locked(filepath.Join(cfg.Cache, ".lock"), func() error {
		cargo, err := exec.LookPath("cargo")
		if err != nil {
			return fmt.Errorf("install the Rust toolchain for a source build: %w", err)
		}
		target := os.Getenv("CARGO_TARGET_DIR")
		if target == "" {
			target = filepath.Join(cfg.Cache, "cargo-target")
		}
		if err = run(ctx, cargo, "build", "--offline", "--manifest-path", filepath.Join(cfg.Root, "rust", "Cargo.toml"), "--target-dir", target, "-p", a.pkg+"-ffi", "--profile", "release-ffi"); err != nil {
			return err
		}
		stem := strings.ReplaceAll(a.pkg, "-", "_")
		if runtime.GOOS == "windows" {
			return Stage(filepath.Join(target, "release-ffi", stem+"_ffi.lib"), dst)
		}
		temp, err := os.MkdirTemp(cfg.Cache, "slim-")
		if err != nil {
			return err
		}
		defer os.RemoveAll(temp)
		slim := filepath.Join(temp, a.name)
		err = run(ctx, filepath.Join(cfg.Root, "scripts", "slim-staticlib.sh"), "--crate", a.pkg, "--input", filepath.Join(target, "release-ffi", "lib"+stem+"_ffi.a"), "--output", slim)
		if err != nil {
			return err
		}
		return Stage(slim, dst)
	})
	if err != nil {
		return "", err
	}
	return dst, nil
}

// Stage atomically installs one library in the cgo linker search directory.
func Stage(src, dst string) error {
	if err := os.MkdirAll(filepath.Dir(dst), 0755); err != nil {
		return err
	}
	in, err := os.Open(src)
	if err != nil {
		return err
	}
	defer in.Close()
	f, err := os.CreateTemp(filepath.Dir(dst), ".stage-*")
	if err != nil {
		return err
	}
	defer os.Remove(f.Name())
	_, err = in.WriteTo(f)
	closeErr := f.Close()
	if err != nil {
		return err
	}
	if closeErr != nil {
		return closeErr
	}
	return os.Rename(f.Name(), dst)
}

func (cfg Config) Setup(ctx context.Context, out string) error {
	type library struct{ src, dst string }
	var libraries []library
	for _, pkg := range []string{"allblue", "allblue-hid"} {
		p, err := cfg.Resolve(ctx, pkg)
		if err != nil {
			return err
		}
		a, _ := host(pkg)
		libraries = append(libraries, library{p, filepath.Join(out, a.name)})
	}
	for _, lib := range libraries {
		if err := Stage(lib.src, lib.dst); err != nil {
			return err
		}
	}
	return nil
}
