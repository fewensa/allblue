package allblue_test

import (
	"context"
	"errors"
	"testing"
	"time"

	ab "github.com/fewensa/allblue/go"
	cfg "github.com/fewensa/allblue/go/net"
)

func TestDiscoveryState(t *testing.T) {
	_, port := tcpPeer(t)
	ctx, cancel := context.WithTimeout(context.Background(), 4*time.Second)
	defer cancel()
	states, err := ab.WatchDiscoveryState(ctx, ab.TransportNet)
	if err != nil {
		t.Fatal(err)
	}
	want := func(value bool) {
		t.Helper()
		select {
		case got, ok := <-states:
			if !ok || got != value {
				t.Fatalf("state=%t open=%t, want %t", got, ok, value)
			}
		case <-ctx.Done():
			t.Fatal(ctx.Err())
		}
	}
	want(false)
	if active, err := ab.IsDiscovering(ab.TransportNet); active || err != nil {
		t.Fatal(active, err)
	}
	_, err = ab.DiscoverNet(ctx, cfg.NetDiscoveryOptions{TcpCandidates: []cfg.TcpCandidate{{Host: host, Port: port}}})
	if err != nil {
		t.Fatal(err)
	}
	want(true)
	want(false)
	cancel()
	select {
	case _, ok := <-states:
		if ok {
			t.Fatal("watch stayed open")
		}
	case <-time.After(time.Second):
		t.Fatal("blocked reader did not exit")
	}
	if _, err := ab.WatchDiscoveryState(ctx, ab.TransportNet); !errors.Is(err, context.Canceled) {
		t.Fatal(err)
	}
}
