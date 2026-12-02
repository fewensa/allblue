package nativefetch

import (
	"archive/tar"
	"archive/zip"
	"bytes"
	"compress/gzip"
	"context"
	"crypto/sha256"
	"errors"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

func bundle(t *testing.T, a artifact, names ...string) []byte {
	t.Helper()
	var buf bytes.Buffer
	if strings.HasSuffix(a.asset, ".zip") {
		z := zip.NewWriter(&buf)
		for _, name := range names {
			w, err := z.Create(name)
			if err != nil {
				t.Fatal(err)
			}
			if _, err = w.Write([]byte("static")); err != nil {
				t.Fatal(err)
			}
		}
		if err := z.Close(); err != nil {
			t.Fatal(err)
		}
	} else {
		gz := gzip.NewWriter(&buf)
		w := tar.NewWriter(gz)
		for _, name := range names {
			if err := w.WriteHeader(&tar.Header{Name: name, Mode: 0644, Size: 6}); err != nil {
				t.Fatal(err)
			}
			if _, err := w.Write([]byte("static")); err != nil {
				t.Fatal(err)
			}
		}
		if err := w.Close(); err != nil {
			t.Fatal(err)
		}
		if err := gz.Close(); err != nil {
			t.Fatal(err)
		}
	}
	return buf.Bytes()
}

func pinned(t *testing.T, a artifact, body []byte) string {
	t.Helper()
	sum := fmt.Sprintf("%x", sha256.Sum256(body))
	previous, exists := NativeHashes[a.asset]
	NativeHashes[a.asset] = sum
	t.Cleanup(func() {
		if exists {
			NativeHashes[a.asset] = previous
		} else {
			delete(NativeHashes, a.asset)
		}
	})
	return sum
}

func TestResolverProcess(t *testing.T) {
	if os.Getenv("T30_RESOLVER_CHILD") != "1" {
		return
	}
	a, err := host("allblue")
	if err != nil {
		t.Fatal(err)
	}
	NativeHashes[a.asset] = os.Getenv("T30_TEST_PIN")
	cfg := Config{Cache: os.Getenv("T30_TEST_CACHE"), Mirror: os.Getenv("T30_TEST_MIRROR")}
	if _, err = cfg.Resolve(context.Background(), a.pkg); err != nil {
		t.Fatal(err)
	}
}

func TestColdCacheContentionAndOfflineReuse(t *testing.T) {
	a, err := host("allblue")
	if err != nil {
		t.Skip(err)
	}
	body := bundle(t, a, a.member)
	sum := pinned(t, a, body)
	var calls atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if r.URL.Path != "/prefix/v"+Version+"/"+a.asset {
			http.NotFound(w, r)
			return
		}
		time.Sleep(50 * time.Millisecond)
		w.Write(body)
	}))
	defer server.Close()
	cfg := Config{Cache: t.TempDir(), Mirror: server.URL + "/prefix"}
	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	var wg sync.WaitGroup
	for i := 0; i < 16; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			cmd := exec.CommandContext(ctx, os.Args[0], "-test.run=^TestResolverProcess$")
			cmd.Env = append(os.Environ(), "T30_RESOLVER_CHILD=1", "T30_TEST_PIN="+sum, "T30_TEST_CACHE="+cfg.Cache, "T30_TEST_MIRROR="+cfg.Mirror)
			if out, err := cmd.CombinedOutput(); err != nil {
				t.Errorf("%v: %s", err, out)
			}
		}()
	}
	wg.Wait()
	cfg.Offline = true
	p, err := cfg.Resolve(ctx, a.pkg)
	if err != nil {
		t.Fatal(err)
	}
	if calls.Load() != 1 {
		t.Fatalf("%d downloads", calls.Load())
	}
	b, err := os.ReadFile(p)
	if err != nil || string(b) != "static" {
		t.Fatal(string(b), err)
	}
	if err = os.WriteFile(p, []byte("damaged"), 0600); err != nil {
		t.Fatal(err)
	}
	if _, err = cfg.Resolve(ctx, a.pkg); !errors.Is(err, ErrOffline) {
		t.Fatal(err)
	}
	cfg.Offline = false
	if _, err = cfg.Resolve(ctx, a.pkg); err != nil || calls.Load() != 2 {
		t.Fatal(err, calls.Load())
	}
}

func TestResolverRejectsCorruptOrUnsafeRelease(t *testing.T) {
	a, err := host("allblue-hid")
	if err != nil {
		t.Skip(err)
	}
	for _, tc := range []struct {
		name    string
		members []string
		corrupt bool
	}{
		{"checksum", []string{a.member}, true},
		{"traversal", []string{a.member, "../escape"}, false},
		{"absolute", []string{"/escape", a.member}, false},
		{"missing", []string{"other"}, false},
		{"duplicate", []string{a.member, a.member}, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			body := bundle(t, a, tc.members...)
			pinned(t, a, body)
			if tc.corrupt {
				body = append(body, 0)
			}
			s := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { w.Write(body) }))
			defer s.Close()
			cfg := Config{Cache: t.TempDir(), Mirror: s.URL}
			if _, err := cfg.Resolve(context.Background(), a.pkg); err == nil || tc.corrupt && !errors.Is(err, ErrChecksum) {
				t.Fatal(err)
			}
			entries, err := os.ReadDir(cfg.Cache)
			if err != nil {
				t.Fatal(err)
			}
			for _, e := range entries {
				if !strings.HasSuffix(e.Name(), ".lock") {
					t.Fatalf("left %s", e.Name())
				}
			}
		})
	}
}

func TestOverridePrecedesBuildAndOffline(t *testing.T) {
	a, err := host("allblue")
	if err != nil {
		t.Skip(err)
	}
	cfg := Config{Cache: t.TempDir(), Override: t.TempDir(), Offline: true, Source: true}
	name := filepath.Base(a.member)
	want := filepath.Join(cfg.Override, name)
	if err = os.WriteFile(want, []byte("local"), 0600); err != nil {
		t.Fatal(err)
	}
	p, err := cfg.Resolve(context.Background(), a.pkg)
	if err != nil || p != want {
		t.Fatal(p, err)
	}
	if _, err = cfg.Resolve(context.Background(), "allblue-hid"); !errors.Is(err, os.ErrNotExist) {
		t.Fatal(err)
	}
}

func TestReleaseChecksumFallback(t *testing.T) {
	a, err := host("allblue")
	if err != nil {
		t.Skip(err)
	}
	old := NativeHashes
	NativeHashes = map[string]string{}
	defer func() { NativeHashes = old }()
	body := bundle(t, a, a.member)
	sum := fmt.Sprintf("%X", sha256.Sum256(body))
	for _, tc := range []struct {
		name, entry string
		ok          bool
	}{
		{"valid", sum + "  " + a.asset, true},
		{"missing", sum + "  other", false},
		{"wrong", strings.Repeat("a", 64) + "  " + a.asset, false},
		{"invalid", "bad  " + a.asset, false},
		{"zero", strings.Repeat("0", 64) + "  " + a.asset, false},
		{"duplicate", strings.Repeat(sum+"  "+a.asset+"\n", 2), false},
		{"unavailable", "", false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				switch r.URL.Path {
				case "/mirror/v" + Version + "/SHA256SUMS.txt":
					if tc.entry == "" {
						http.NotFound(w, r)
						return
					}
					fmt.Fprintln(w, tc.entry)
				case "/mirror/v" + Version + "/" + a.asset:
					w.Write(body)
				default:
					http.NotFound(w, r)
				}
			}))
			defer server.Close()
			cfg := Config{Cache: t.TempDir(), Mirror: server.URL + "/mirror"}
			_, err := cfg.Resolve(context.Background(), a.pkg)
			if (err == nil) != tc.ok {
				t.Fatalf("unexpected result: %v", err)
			}
			if tc.ok {
				cfg.Offline = true
				if _, err := cfg.Resolve(context.Background(), a.pkg); err != nil {
					t.Fatal(err)
				}
			}
		})
	}
}
