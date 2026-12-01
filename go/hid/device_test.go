package hid

import (
	"bytes"
	"context"
	"errors"
	"os"
	"testing"
	"time"

	native "github.com/fewensa/allblue/go/internal/ffi/hid"
)

func TestHIDLoopback(t *testing.T) {
	raw, err := native.Loopback()
	if err != nil {
		t.Fatal(err)
	}
	d := newDevice(raw)
	defer d.Close()
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	reports := d.WatchInputReports(ctx)
	p := []byte{0, 1, 255}
	buf := make([]byte, 8)
	if n, err := d.WriteOutputReport(5, p); n != 3 || err != nil {
		t.Fatal(n, err)
	}
	id, n, err := d.ReadInputReport(buf, time.Second)
	if err != nil || id != 5 || !bytes.Equal(buf[:n], p) {
		t.Fatal(id, n, err)
	}
	select {
	case r := <-reports:
		if r.ReportID != 5 || !bytes.Equal(r.Payload, p) {
			t.Fatal(r)
		}
	case <-time.After(time.Second):
		t.Fatal("no report")
	}
	if err = d.SendFeatureReport(2, p); err != nil {
		t.Fatal(err)
	}
	n, err = d.GetFeatureReport(2, buf)
	if err != nil || !bytes.Equal(buf[:n], p) {
		t.Fatal(n, err)
	}
	if _, err = d.WriteOutputReport(0, nil); err != nil {
		t.Fatal(err)
	}
	if err = d.ClearReadBuffer(); err != nil {
		t.Fatal(err)
	}
	if _, _, err = d.ReadInputReport(buf, 0); !errors.Is(err, os.ErrDeadlineExceeded) {
		t.Fatal(err)
	}
	cancel()
	for range reports {
	}
	done := make(chan error, 1)
	go func() { _, _, err := d.ReadInputReport(buf, -1); done <- err }()
	if err = d.Close(); err != nil {
		t.Fatal(err)
	}
	if err = <-done; !errors.Is(err, ErrDisconnected) {
		t.Fatal(err)
	}
}

func TestHIDDiscoverCancel(t *testing.T) {
	if _, err := Devices(nil); err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	updates, err := Discover(ctx, nil)
	if err != nil {
		t.Fatal(err)
	}
	cancel()
	for range updates {
	}
}
