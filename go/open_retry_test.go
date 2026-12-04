package allblue_test

import (
	"context"
	"errors"
	"os"
	"testing"
	"time"

	ab "github.com/fewensa/allblue/go"
)

func TestBoundedOpen(t *testing.T) {
	peer, port := tcpPeer(t)
	ep := ab.TcpEndpoint{Host: host, Port: port}
	policy := ab.OpenRetry{MaxAttempts: 2, Delay: time.Second, Timeout: 3 * time.Second}
	opts := ab.OpenOptions{Retry: &policy}
	ctx, cancel := context.WithTimeout(context.Background(), 4*time.Second)
	defer cancel()
	channel, err := ab.OpenWithOptions(ctx, ep, opts)
	if err != nil {
		t.Fatal(err)
	}
	channel.Close()
	peer.Close()

	policy.Timeout = 50 * time.Millisecond
	start := time.Now()
	_, err = ab.Open(ctx, ep, opts)
	if !errors.Is(err, os.ErrDeadlineExceeded) || time.Since(start) >= policy.Delay {
		t.Fatalf("expected deadline during delay, got %v after %v", err, time.Since(start))
	}
	policy.Timeout = 3 * time.Second
	waiting, stop := context.WithCancel(ctx)
	timer := time.AfterFunc(50*time.Millisecond, stop)
	defer timer.Stop()
	start = time.Now()
	_, err = ab.Open(waiting, ep, opts)
	if !errors.Is(err, context.Canceled) || time.Since(start) >= policy.Delay {
		t.Fatalf("expected cancellation during delay, got %v after %v", err, time.Since(start))
	}
	policy.MaxAttempts = 0
	if _, err := ab.Open(ctx, ep, opts); !errors.Is(err, ab.ErrInvalidArg) {
		t.Fatalf("invalid retry returned %v", err)
	}
}
