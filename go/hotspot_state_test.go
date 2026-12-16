package allblue_test

import (
	"context"
	"os"
	"path/filepath"
	"runtime"
	"testing"
	"time"

	ab "github.com/fewensa/allblue/go"
)

func hotspotFixture(t *testing.T) string {
	t.Helper()
	if runtime.GOOS != "linux" {
		t.Skip("requires the Linux NetworkManager fixture")
	}
	fixture, err := os.ReadFile("../rust/crates/allblue-net/tests/fixtures/nmcli.sh")
	if os.IsNotExist(err) {
		t.Skip("requires the fixture from the ALLBlue repository")
	}
	if err != nil {
		t.Fatal(err)
	}
	dir := t.TempDir()
	if err := os.WriteFile(filepath.Join(dir, "nmcli"), fixture, 0o700); err != nil {
		t.Fatal(err)
	}
	t.Setenv("PATH", dir+string(os.PathListSeparator)+os.Getenv("PATH"))
	return dir
}

func TestCloseDrainsHotspotStateWatches(t *testing.T) {
	hotspotFixture(t)
	ctx, cancel := context.WithTimeout(context.Background(), 4*time.Second)
	defer cancel()
	session, err := (ab.WifiHotspot{}).ConnectContext(ctx, ab.WifiHotspotConfig{SSID: "Printer"})
	if err != nil {
		t.Fatal(err)
	}
	defer session.Close()
	start := func() <-chan ab.WifiHotspotState {
		t.Helper()
		watch, err := session.WatchState(ctx)
		if err != nil {
			t.Fatal(err)
		}
		return watch
	}
	first, unread := start(), start()
	select {
	case state, ok := <-first:
		if !ok || state != ab.WifiHotspotConnected {
			t.Fatalf("initial observation = %v, %v", state, ok)
		}
	case <-ctx.Done():
		t.Fatal(ctx.Err())
	}
	if err := session.Close(); err != nil {
		t.Fatal(err)
	}
	for _, watch := range []<-chan ab.WifiHotspotState{first, unread} {
		select {
		case state, ok := <-watch:
			if ok {
				t.Fatalf("state after close = %v", state)
			}
		default:
			t.Fatal("close returned before draining the watch")
		}
	}
}

func TestAbandonedHotspotReleasesTemporaryProfile(t *testing.T) {
	dir := hotspotFixture(t)
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	watch := func() <-chan ab.WifiHotspotState {
		session, err := (ab.WifiHotspot{}).ConnectContext(ctx, ab.WifiHotspotConfig{SSID: "Printer"})
		if err != nil {
			t.Fatal(err)
		}
		states, err := session.WatchState(ctx)
		if err != nil {
			t.Fatal(err)
		}
		return states
	}()
	for {
		runtime.GC()
		if _, err := os.Stat(filepath.Join(dir, "current")); os.IsNotExist(err) {
			break
		}
		select {
		case <-ctx.Done():
			t.Fatal("temporary profile was not removed")
		case <-time.After(10 * time.Millisecond):
		}
	}
	for {
		select {
		case _, ok := <-watch:
			if !ok {
				return
			}
		case <-ctx.Done():
			t.Fatal("watch was not released")
		}
	}
}
