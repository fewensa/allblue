package allblue_test

import (
	"bytes"
	"context"
	"testing"
	"time"

	ab "github.com/fewensa/allblue/go"
	cfg "github.com/fewensa/allblue/go/net"
)

func TestTCPWatchContinuesPastUnusedPullBuffer(t *testing.T) {
	listener, port := tcpPeer(t)
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	ch, err := ab.Open(ctx, cfg.TcpEndpoint{Host: host, Port: port, ReadBufferCapacity: 256})
	if err != nil {
		t.Fatal(err)
	}
	defer ch.Close()
	peer, err := listener.Accept()
	if err != nil {
		t.Fatal(err)
	}
	defer peer.Close()

	watchCtx, stopWatching := context.WithCancel(ctx)
	defer stopWatching()
	watch := ch.Watch(watchCtx)
	payload := bytes.Repeat([]byte{0xab, 0x00, 0x71, 0x68}, 4096)
	if deadline, ok := ctx.Deadline(); ok {
		if err := peer.SetWriteDeadline(deadline); err != nil {
			t.Fatal(err)
		}
	}
	if _, err := peer.Write(payload); err != nil {
		t.Fatal(err)
	}
	var received []byte
	for len(received) < len(payload) {
		select {
		case chunk, ok := <-watch:
			if !ok {
				t.Fatalf("watch closed after %d of %d bytes", len(received), len(payload))
			}
			received = append(received, chunk...)
		case <-ctx.Done():
			t.Fatalf("watch received %d of %d bytes: %v", len(received), len(payload), ctx.Err())
		}
	}
	if !bytes.Equal(received, payload) {
		t.Fatalf("watch received %d incorrect bytes", len(received))
	}
	if err := ch.ClearReadBuffer(); err != nil {
		t.Fatal(err)
	}
	stopWatching()
	select {
	case _, ok := <-watch:
		if ok {
			t.Fatal("received an unexpected chunk after cancelling watch")
		}
	case <-ctx.Done():
		t.Fatal("watch stayed open after cancellation")
	}
}
