package allblue

import (
	"context"
	"errors"
	"os"
	"testing"
	"time"
)

func expectStatus(t *testing.T, err error, code int32, cause error) {
	t.Helper()
	var status *Error
	if !errors.As(err, &status) || status.Code != code || !errors.Is(err, cause) {
		t.Fatalf("got %v, want status %d and cause %v", err, code, cause)
	}
}

func TestContextIO(t *testing.T) {
	c, _ := loop(t)
	ctx, cancel := context.WithCancel(context.Background())
	result := make(chan error, 1)
	go func() { _, err := c.ReadContext(ctx, make([]byte, 1)); result <- err }()
	cancel()
	expectStatus(t, next(t, result), ErrorCodeCancelled, context.Canceled)
	_, err := c.WriteContext(ctx, []byte{1})
	expectStatus(t, err, ErrorCodeCancelled, context.Canceled)
	if c.State() != StateConnected {
		t.Fatal("pre-cancelled write closed the channel")
	}
	deadline, stop := context.WithTimeout(context.Background(), time.Millisecond)
	defer stop()
	_, err = c.ReadContext(deadline, make([]byte, 1))
	expectStatus(t, err, ErrorCodeTimeout, os.ErrDeadlineExceeded)
	if err := c.SetReadDeadline(time.Now()); err != nil {
		t.Fatal(err)
	}
	_, err = c.Read(make([]byte, 1))
	expectStatus(t, err, ErrorCodeTimeout, os.ErrDeadlineExceeded)
}

func TestWireCodes(t *testing.T) {
	expectStatus(t, &Error{Code: -11}, ErrorCodeCancelled, context.Canceled)
	expectStatus(t, &Error{Code: -4}, ErrorCodeTimeout, os.ErrDeadlineExceeded)
	if WifiSecurityUnsupported != 3 {
		t.Fatal(WifiSecurityUnsupported)
	}
	_, err := ConnectHotspot(context.Background(), WifiHotspotConfig{SSID: "test", Security: WifiSecurityUnsupported})
	if !errors.Is(err, ErrUnsupported) {
		t.Fatal(err)
	}
}

type observedContext struct {
	context.Context
	waiting chan struct{}
}

func (ctx observedContext) Done() <-chan struct{} {
	select {
	case ctx.waiting <- struct{}{}:
	default:
	}
	return ctx.Context.Done()
}

func TestCancelBlockedWrite(t *testing.T) {
	c, _ := loop(t)
	if err := c.SetCustomFlow(CustomFlowConfig{ParsePacket: func([]byte) FlowDecision { return FlowDecision{} }}); err != nil {
		t.Fatal(err)
	}
	base, cancel := context.WithCancel(context.Background())
	defer cancel()
	ctx := observedContext{base, make(chan struct{}, 1)}
	result := make(chan error, 1)
	go func() { result <- c.writeWithContext(ctx, []byte{1}, WriteCustomFlow) }()
	next(t, ctx.waiting)
	cancel()
	expectStatus(t, next(t, result), ErrorCodeCancelled, context.Canceled)
}
