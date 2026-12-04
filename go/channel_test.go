package allblue

import (
	"bufio"
	"bytes"
	"context"
	"errors"
	"io"
	"os"
	"sync"
	"testing"
	"time"

	"github.com/fewensa/allblue/go/ble"
	"github.com/fewensa/allblue/go/internal/ffi"
	"github.com/fewensa/allblue/go/serial"
	"github.com/fewensa/allblue/go/usb"
)

func loop(t *testing.T) (*Channel, func([]byte)) {
	t.Helper()
	raw, push, err := ffi.Loopback()
	if err != nil {
		t.Fatal(err)
	}
	c := newChannel(raw)
	t.Cleanup(func() {
		if err := c.Close(); err != nil {
			t.Error(err)
		}
	})
	return c, push
}

func next[T any](t *testing.T, ch <-chan T) T {
	t.Helper()
	select {
	case v, ok := <-ch:
		if !ok {
			t.Fatal("subscription ended early")
		}
		return v
	case <-time.After(2 * time.Second):
		t.Fatal("subscription stalled")
	}
	panic("unreachable")
}

func ended[T any](t *testing.T, ch <-chan T) {
	t.Helper()
	timer := time.NewTimer(2 * time.Second)
	defer timer.Stop()
	for {
		select {
		case _, ok := <-ch:
			if !ok {
				return
			}
		case <-timer.C:
			t.Fatal("subscription still open")
		}
	}
}

func TestIoCopyAndChunking(t *testing.T) {
	c, _ := loop(t)
	if c.MaxPacketSize() != 182 || c.State() != StateConnected {
		t.Fatal(c.MaxPacketSize(), c.State())
	}
	payload := bytes.Repeat([]byte{1, 2, 3, 4}, 16384)
	if n, err := io.Copy(c, bytes.NewReader(payload)); err != nil || n != int64(len(payload)) {
		t.Fatal(n, err)
	}
	got := make([]byte, len(payload))
	c.SetReadDeadline(time.Now().Add(time.Second))
	if _, err := io.ReadFull(bufio.NewReader(c), got); err != nil || !bytes.Equal(got, payload) {
		t.Fatal(err)
	}
	if err := c.WriteWithMode(payload, WriteSinglePacket); !errors.Is(err, ErrPacketTooBig) {
		t.Fatal(err)
	}
}

func TestBroadcastTeeWatchAndReadExact(t *testing.T) {
	c, _ := loop(t)
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	a, b := c.Watch(ctx), c.Watch(ctx)
	frame := bytes.Repeat([]byte{7}, 32)
	if _, err := c.Write([]byte("old")); err != nil {
		t.Fatal(err)
	}
	if err := c.ClearReadBuffer(); err != nil {
		t.Fatal(err)
	}
	got := make([]byte, 32)
	if n, err := c.TryRead(got); n != 0 || err != nil {
		t.Fatal(n, err)
	}
	if _, err := c.Write(frame); err != nil {
		t.Fatal(err)
	}
	c.SetReadDeadline(time.Now().Add(time.Second))
	if err := c.ReadExact(got); err != nil || !bytes.Equal(got, frame) {
		t.Fatal(err, got)
	}
	for _, ch := range []<-chan []byte{a, b} {
		if string(next(t, ch)) != "old" || !bytes.Equal(next(t, ch), frame) {
			t.Fatal("watch lost frame")
		}
	}
	cancel()
	ended(t, a)
	ended(t, b)
}

func TestWatchPackets(t *testing.T) {
	c, _ := loop(t)
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	events := c.WatchPackets(ctx)
	packets := [][]byte{{1, 2}, {3, 4, 5}}
	for _, data := range packets {
		if _, err := c.Write(data); err != nil {
			t.Fatal(err)
		}
	}
	for _, want := range packets {
		got := next(t, events)
		if !bytes.Equal(got.Data, want) || got.ServiceUUID != "" || got.CharacteristicUUID != "" {
			t.Fatalf("got %+v, want untagged packet %v", got, want)
		}
	}
	cancel()
	ended(t, events)
}

func TestUsbDiscoveryPreservesDeviceID(t *testing.T) {
	device := ALLBlueDevice{ID: "port-2", Transport: TransportUsb, Usb: &UsbDetail{VID: 2, PID: 3}}
	ep, err := device.ToEndpoint()
	if err != nil {
		t.Fatal(err)
	}
	if got := ep.(usb.Endpoint); got.DeviceID != device.ID || got.VID != 2 || got.PID != 3 {
		t.Fatalf("unexpected USB endpoint: %+v", got)
	}
}

func TestCustomAndIvtFlow(t *testing.T) {
	c, push := loop(t)
	if WriteModeCustomFlow != 1000 || ble.ProfileCustom != 1000 {
		t.Fatal("unexpected ABI values")
	}
	c.SetWriteDeadline(time.Now().Add(2 * time.Second))
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	packets := c.Watch(ctx)
	push([]byte{2, 4, 0})
	push([]byte{1, 2})
	if err := c.WriteWithMode(make([]byte, 7), WriteIvtFF03); err != nil {
		t.Fatal(err)
	}
	if len(next(t, packets)) != 4 || len(next(t, packets)) != 3 {
		t.Fatal("IVT slicing")
	}
	f := CustomFlowConfig{ParsePacket: func(p []byte) FlowDecision {
		if p[0] == 0xa6 {
			return FlowDecision{NewMTU: int32(p[1])}
		}
		return FlowDecision{CreditDelta: int32(p[1])}
	}}
	if err := c.SetCustomFlow(f); err != nil {
		t.Fatal(err)
	}
	if err := c.SetCustomFlow(f); err != nil {
		t.Fatal(err)
	}
	push([]byte{0xa6, 128, 0})
	push([]byte{0xa5, 4})
	if err := c.WriteWithMode(make([]byte, 512), WriteCustomFlow); err != nil {
		t.Fatal(err)
	}
	for i := 0; i < 4; i++ {
		if len(next(t, packets)) != 128 {
			t.Fatal("custom slicing")
		}
	}
}

func TestReadDeadlineAndGracefulEOF(t *testing.T) {
	c, _ := loop(t)
	c.SetReadDeadline(time.Now().Add(40 * time.Millisecond))
	if _, err := c.Read(make([]byte, 2)); !errors.Is(err, os.ErrDeadlineExceeded) {
		t.Fatal(err)
	}
	c.SetDeadline(time.Time{})
	states := c.WatchState(context.Background())
	data := c.Watch(context.Background())
	if err := c.Close(); err != nil {
		t.Fatal(err)
	}
	if next(t, states) != StateDisconnected {
		t.Fatal("missing disconnect")
	}
	ended(t, states)
	ended(t, data)
	if _, err := io.ReadAll(c); err != nil {
		t.Fatal(err)
	}
}

func TestWriteDeadline(t *testing.T) {
	c, _ := loop(t)
	if err := c.SetCustomFlow(CustomFlowConfig{ParsePacket: func([]byte) FlowDecision { return FlowDecision{} }}); err != nil {
		t.Fatal(err)
	}
	c.SetWriteDeadline(time.Now().Add(30 * time.Millisecond))
	if err := c.WriteWithMode([]byte{1}, WriteCustomFlow); !errors.Is(err, os.ErrDeadlineExceeded) {
		t.Fatal(err)
	}
}

func TestConcurrentCloseAndWatchRace(t *testing.T) {
	c, _ := loop(t)
	var wg sync.WaitGroup
	start := make(chan struct{})
	for _, fn := range []func(){func() { c.Read(make([]byte, 4)) }, func() { c.TryRead(make([]byte, 4)) }, func() { c.ClearReadBuffer() }, func() { c.Write([]byte("echo")) }, func() {
		c.SetCustomFlow(CustomFlowConfig{ParsePacket: func([]byte) FlowDecision { return FlowDecision{} }})
	}, func() {
		for range c.Watch(context.Background()) {
		}
	}, func() { c.Close() }, func() { c.Close() }} {
		wg.Add(1)
		go func() { defer wg.Done(); <-start; fn() }()
	}
	close(start)
	wg.Wait()
}

func TestDevicesAndDiscoverCancel(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	ds, err := Devices(TransportAll, func(d ALLBlueDevice) bool { return d.Transport == TransportSerial })
	if err != nil {
		t.Fatal(err)
	}
	for _, d := range ds {
		if d.Transport != TransportSerial {
			t.Fatal(d)
		}
		if _, err = d.ToEndpoint(); err != nil {
			t.Fatal(err)
		}
	}
	ep, err := (ALLBlueDevice{Transport: TransportSerial, Serial: &SerialDetail{Path: "/dev/ttyS1"}}).ToEndpoint()
	if err != nil || ep.(serial.Endpoint).Path != "/dev/ttyS1" {
		t.Fatal(ep, err)
	}
	updates, err := Discover(ctx, TransportAll, nil)
	if err != nil {
		t.Fatal(err)
	}
	cancel()
	ended(t, updates)
	if _, err := Open(ctx, ble.Endpoint{}); !errors.Is(err, context.Canceled) {
		t.Fatal(err)
	}
	if _, err := Devices(Transport(99), nil); !errors.Is(err, ErrInvalidArg) {
		t.Fatal(err)
	}
}

func TestFlowReplacementWaitsForCallback(t *testing.T) {
	c, push := loop(t)
	entered, release := make(chan struct{}), make(chan struct{})
	first := CustomFlowConfig{ParsePacket: func([]byte) FlowDecision {
		close(entered)
		<-release
		return FlowDecision{}
	}}
	if err := c.SetCustomFlow(first); err != nil {
		t.Fatal(err)
	}
	pushed := make(chan struct{})
	go func() { push([]byte{1}); close(pushed) }()
	<-entered
	replaced := make(chan error, 1)
	go func() {
		replaced <- c.SetCustomFlow(CustomFlowConfig{ParsePacket: func([]byte) FlowDecision { return FlowDecision{} }})
	}()
	select {
	case err := <-replaced:
		close(release)
		<-pushed
		t.Fatalf("replacement returned during callback: %v", err)
	case <-time.After(20 * time.Millisecond):
	}
	close(release)
	<-pushed
	if err := <-replaced; err != nil {
		t.Fatal(err)
	}
}

func TestAdmittedWriteStalledBeforeExecution(t *testing.T) {
	c, _ := loop(t)
	ticket, err := c.raw.PrepareWrite()
	if err != nil {
		t.Fatal(err)
	}
	if err := c.CancelWrites(); err != nil {
		t.Fatal(err)
	}
	report, err := ticket.Execute([]byte("old"), WriteOptions{}, nil)
	if !errors.Is(err, context.Canceled) || report.UnsubmittedBytes != 3 || report.ConfirmedBytes != 0 {
		t.Fatalf("stale: %+v %v", report, err)
	}
	if fresh, err := c.WriteReport([]byte("new"), func() { t.Fatal("unobserved callback") }); err != nil || fresh.ConfirmedBytes != 3 || fresh.ObservesSubmission {
		t.Fatalf("fresh: %+v %v", fresh, err)
	}
	buf := make([]byte, 3)
	if err := c.ReadExact(buf); err != nil || string(buf) != "new" {
		t.Fatal(buf, err)
	}
}
