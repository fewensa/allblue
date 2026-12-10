// Package nativefetch resolves the two pinned native libraries for the host.
package nativefetch

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"time"
)

const Version = "0.2.11"

var ErrChecksum = errors.New("native archive checksum mismatch")
var ErrOffline = errors.New("no verified offline native archive")

type Config struct {
	Cache, Mirror, Override, Root string
	Source, Offline               bool
}

func Environment(root string) (Config, error) {
	cache := os.Getenv("ALLBLUE_CACHE_DIR")
	if cache == "" {
		dir, err := os.UserCacheDir()
		if err != nil {
			return Config{}, err
		}
		cache = filepath.Join(dir, "allblue")
		if runtime.GOOS == "windows" {
			cache = filepath.Join(cache, "cache")
		}
	}
	mirror := os.Getenv("ALLBLUE_MIRROR_URL")
	if mirror == "" {
		mirror = "https://github.com/fewensa/allblue/releases/download"
	}
	source := os.Getenv("ALLBLUE_BUILD_FROM_SOURCE")
	return Config{
		Cache:    cache,
		Mirror:   mirror,
		Root:     root,
		Override: os.Getenv("ALLBLUE_LIB_DIR"),
		Offline:  os.Getenv("ALLBLUE_OFFLINE") == "1",
		Source:   source == "1" || strings.EqualFold(source, "true"),
	}, nil
}

type artifact struct{ pkg, target, asset, member, name string }

func host(pkg string) (artifact, error) {
	if pkg != "allblue" && pkg != "allblue-hid" {
		return artifact{}, fmt.Errorf("unknown library %q", pkg)
	}
	stem := strings.ReplaceAll(pkg, "-", "_")
	target := map[string]string{
		"linux/amd64":   "linux-x86_64-gnu",
		"linux/arm64":   "linux-aarch64-gnu",
		"linux/arm":     "linux-armv7-gnueabihf",
		"windows/amd64": "windows-x86_64",
		"windows/386":   "windows-i686",
		"windows/arm64": "windows-aarch64",
		"darwin/arm64":  "macos-universal",
		"darwin/amd64":  "macos-universal",
	}[runtime.GOOS+"/"+runtime.GOARCH]
	if target == "" {
		return artifact{}, fmt.Errorf("no desktop release for %s/%s", runtime.GOOS, runtime.GOARCH)
	}
	name := "lib" + stem + ".a"
	member := "lib/" + name
	ext := ".tar.gz"
	if runtime.GOOS == "windows" {
		member = "lib/" + stem + "_static.lib"
		ext = ".zip"
	}
	return artifact{pkg, target, pkg + "-v" + Version + "-" + target + ext, member, name}, nil
}

func digest(path string) (string, error) {
	f, err := os.Open(path)
	if err != nil {
		return "", err
	}
	defer f.Close()
	h := sha256.New()
	_, err = io.Copy(h, f)
	return hex.EncodeToString(h.Sum(nil)), err
}

func validPin(pin string) bool {
	b, err := hex.DecodeString(pin)
	return err == nil && len(b) == sha256.Size && pin != strings.Repeat("0", 64)
}

func verified(dir, name, pin string) bool {
	marker, err := os.ReadFile(filepath.Join(dir, ".complete"))
	if err != nil {
		return false
	}
	sum, err := digest(filepath.Join(dir, name))
	cached, _, ok := strings.Cut(string(marker), " ")
	return err == nil && ok && validPin(cached) && (pin == "" || pin == cached) &&
		string(marker) == cached+" "+sum+"\n"
}

func locked(path string, fn func() error) error {
	if err := os.MkdirAll(filepath.Dir(path), 0755); err != nil {
		return err
	}
	f, err := os.OpenFile(path, os.O_CREATE|os.O_RDWR, 0600)
	if err != nil {
		return err
	}
	defer f.Close()
	if err = lock(f); err != nil {
		return err
	}
	return fn()
}

func (cfg Config) Resolve(ctx context.Context, pkg string) (string, error) {
	a, err := host(pkg)
	if err != nil {
		return "", err
	}
	if cfg.Override != "" {
		p := filepath.Join(cfg.Override, a.name)
		if runtime.GOOS == "windows" {
			p = filepath.Join(cfg.Override, filepath.Base(a.member))
		}
		s, err := os.Stat(p)
		if err != nil {
			return "", err
		}
		if !s.Mode().IsRegular() {
			return "", fmt.Errorf("expected a regular library at %s", p)
		}
		return p, nil
	}
	if cfg.Source {
		return cfg.build(ctx, a)
	}
	pin, pinned := NativeHashes[a.asset]
	if pinned && !validPin(pin) {
		return "", fmt.Errorf("invalid release pin for %s", a.asset)
	}
	pin = strings.ToLower(pin)
	dir := filepath.Join(cfg.Cache, "v"+Version, pkg, a.target, "go-static")
	p := filepath.Join(dir, a.name)
	if verified(dir, a.name, pin) {
		return p, nil
	}
	err = locked(filepath.Join(cfg.Cache, "v"+Version+"-"+pkg+"-"+a.target+".lock"), func() error {
		if verified(dir, a.name, pin) {
			return nil
		}
		if cfg.Offline {
			return fmt.Errorf("%w: %s", ErrOffline, dir)
		}
		return cfg.fetch(ctx, a, dir, pin)
	})
	if err != nil {
		return "", err
	}
	return p, nil
}

func (cfg Config) fetch(ctx context.Context, a artifact, dir, pin string) error {
	temp, err := os.MkdirTemp(cfg.Cache, "stage-")
	if err != nil {
		return err
	}
	defer os.RemoveAll(temp)
	archive := filepath.Join(temp, "archive")
	base := strings.TrimRight(cfg.Mirror, "/") + "/v" + Version + "/"
	if pin == "" {
		sums := filepath.Join(temp, "SHA256SUMS.txt")
		if err := download(ctx, base+"SHA256SUMS.txt", sums); err != nil {
			return err
		}
		data, err := os.ReadFile(sums)
		if err != nil {
			return err
		}
		for _, line := range strings.Split(string(data), "\n") {
			digest, name, ok := strings.Cut(strings.TrimSuffix(line, "\r"), "  ")
			if ok && name == a.asset {
				if pin != "" || !validPin(digest) {
					return fmt.Errorf("invalid checksum entry for %s", a.asset)
				}
				pin = strings.ToLower(digest)
			}
		}
		if pin == "" {
			return fmt.Errorf("missing checksum for %s", a.asset)
		}
	}
	url := base + a.asset
	if err := download(ctx, url, archive); err != nil {
		return err
	}
	sum, err := digest(archive)
	if err != nil {
		return err
	}
	if sum != pin {
		return fmt.Errorf("%w: %s", ErrChecksum, a.asset)
	}
	payload := filepath.Join(temp, "payload")
	if err = os.Mkdir(payload, 0755); err != nil {
		return err
	}
	dest := filepath.Join(payload, a.name)
	if err = extract(archive, a, dest); err != nil {
		return err
	}
	sum, err = digest(dest)
	if err != nil {
		return err
	}
	if err = os.WriteFile(filepath.Join(payload, ".complete"), []byte(pin+" "+sum+"\n"), 0644); err != nil {
		return err
	}
	if err = os.MkdirAll(filepath.Dir(dir), 0755); err != nil {
		return err
	}
	if err = os.RemoveAll(dir); err != nil {
		return err
	}
	return os.Rename(payload, dir)
}

func download(ctx context.Context, url, path string) error {
	client := http.Client{Timeout: 90 * time.Second}
	for attempt := 0; ; attempt++ {
		req, err := http.NewRequestWithContext(ctx, "GET", url, nil)
		if err != nil {
			return err
		}
		resp, err := client.Do(req)
		if err == nil {
			if resp.StatusCode == http.StatusOK {
				err = writeFile(path, resp.Body)
			} else {
				err = fmt.Errorf("fetch %s: %s", url, resp.Status)
			}
			resp.Body.Close()
			if err == nil || resp.StatusCode < 500 && resp.StatusCode != http.StatusOK {
				return err
			}
		}
		if attempt == 2 {
			return err
		}
		select {
		case <-ctx.Done():
			return ctx.Err()
		case <-time.After(time.Duration(attempt+1) * 200 * time.Millisecond):
		}
	}
}

func writeFile(path string, r io.Reader) error {
	f, err := os.Create(path)
	if err != nil {
		return err
	}
	_, err = io.Copy(f, r)
	closeErr := f.Close()
	if err != nil {
		return err
	}
	return closeErr
}
