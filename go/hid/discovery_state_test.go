package hid

import (
	"context"
	"testing"
	"time"
)

func TestArrivalMonitorActivity(t *testing.T) {
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	states, err := WatchDiscoveryState(ctx)
	if err != nil {
		t.Fatal(err)
	}
	want := func(expected bool) {
		t.Helper()
		select {
		case got, ok := <-states:
			if !ok || got != expected {
				t.Fatalf("got %t (open %t), want %t", got, ok, expected)
			}
		case <-ctx.Done():
			t.Fatal(ctx.Err())
		}
	}
	monitor := func() func() {
		t.Helper()
		scan, stop := context.WithCancel(ctx)
		events, err := Discover(scan, nil)
		if err != nil {
			stop()
			t.Fatal(err)
		}
		return func() {
			stop()
			for range events {
			}
		}
	}
	want(false)
	first := monitor()
	defer first()
	want(true)
	second := monitor()
	defer second()
	first()
	if active, err := IsDiscovering(); err != nil || !active {
		t.Fatal(active, err)
	}
	second()
	want(false)
	cancel()
	select {
	case _, ok := <-states:
		if ok {
			t.Fatal("unexpected state after cancellation")
		}
	case <-time.After(time.Second):
		t.Fatal("blocked reader did not exit")
	}
}
