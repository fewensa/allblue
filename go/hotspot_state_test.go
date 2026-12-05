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

func TestCloseDrainsHotspotStateWatches(t *testing.T) {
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
