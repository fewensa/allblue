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

func TestHIDOutputReportCutoffRetainsIndependentInputAndFeatures(t *testing.T) {
	raw, err := native.Loopback()
	if err != nil {
		t.Fatal(err)
	}
	device := newDevice(raw)
	defer device.Close()
	ticket, err := raw.PrepareOutput()
	if err != nil {
		t.Fatal(err)
	}
	if err := device.CancelWrites(); err != nil {
		t.Fatal(err)
	}
	old, err := ticket.Execute(7, []byte{1, 2}, nil)
	if !errors.Is(err, context.Canceled) || old.Outcome != WriteCancelled || old.ConfirmedBytes != 0 || old.UnsubmittedBytes != 2 {
		t.Fatalf("cancelled report %+v: %v", old, err)
	}
	payload := []byte{5, 6, 7}
	written, err := device.WriteReport(6, payload, func() { t.Error("opaque driver reported submission") })
	if err != nil || written.ReportID != 6 || written.Outcome != WriteSuccess || written.ConfirmedBytes != 3 ||
		written.Confirmation != WriteDriverAccepted || written.ObservesSubmission {
		t.Fatalf("fresh report %+v: %v", written, err)
	}
	if err := device.SendFeatureReport(1, payload); err != nil {
		t.Fatal(err)
	}
	var data [8]byte
	id, n, err := device.ReadInputReport(data[:], time.Second)
	if err != nil || id != 6 || !bytes.Equal(data[:n], payload) {
		t.Fatal(id, n, err)
	}
	n, err = device.GetFeatureReport(1, data[:])
	if err != nil || !bytes.Equal(data[:n], payload) {
		t.Fatal(n, err)
	}
}
