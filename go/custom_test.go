package allblue_test

import (
	"bytes"
	"context"
	"errors"
	"net"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	ab "github.com/fewensa/allblue/go"
	"github.com/fewensa/allblue/go/ble"
)

type externalDriver struct {
	sink        ab.DriverSink
	attach      func() error
	write       func([]byte, ab.DriverWriteControl) (ab.DriverWriteResult, error)
	closed      chan struct{}
	detached    atomic.Int32
	closeCount  atomic.Int32
	attachCount atomic.Int32
}

func (d *externalDriver) Attach(sink ab.DriverSink) error {
	d.sink = sink
	d.attachCount.Add(1)
	if d.attach != nil {
		return d.attach()
	}
	return nil
}
func (d *externalDriver) Detach(ab.DriverSink) { d.detached.Add(1) }
func (d *externalDriver) MaxPacketSize() int   { return 64 }
func (d *externalDriver) WriteReady() bool     { return true }
func (d *externalDriver) WritePacket(data []byte, control ab.DriverWriteControl) (ab.DriverWriteResult, error) {
	if d.write != nil {
		return d.write(data, control)
	}
	d.sink.Push(data)
	return ab.DriverWriteResult{ConfirmedBytes: len(data)}, nil
}
func (d *externalDriver) Close() error {
	if d.closeCount.Add(1) == 1 && d.closed != nil {
		close(d.closed)
	}
	return nil
}

func TestCustomBorrowsCallerUDPSocketAndPreservesDatagrams(t *testing.T) {
	peer, port := udpPeer(t)
	socket, err := net.DialUDP("udp4", nil, &net.UDPAddr{IP: net.ParseIP(host), Port: int(port)})
	if err != nil {
		t.Fatal(err)
	}
	defer socket.Close()
	deadline := time.Now().Add(4 * time.Second)
	if err := socket.SetDeadline(deadline); err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithDeadline(context.Background(), deadline)
	defer cancel()
	driver := &externalDriver{write: func(payload []byte, control ab.DriverWriteControl) (ab.DriverWriteResult, error) {
		count, err := socket.Write(payload)
		if err == nil {
			control.Submitted()
		}
		return ab.DriverWriteResult{ConfirmedBytes: count}, err
	}}
	ch, err := ab.Open(ctx, ab.CustomEndpoint{
		Driver: driver, Framing: ab.DriverDatagram, Confirmation: ab.WriteOSAccepted, ObservesSubmission: true,
	})
	if err != nil {
		t.Fatal(err)
	}
	defer ch.Close()
	if _, ok := ch.BLE(); ok {
		t.Fatal("plain driver exposes BLE capability")
	}
	packets := ch.WatchPackets(ctx)
	var buffer [64]byte
	for _, payload := range [][]byte{{1, 0, 3}, {4, 5}} {
		submitted := 0
		report, err := ch.WriteReport(payload, func() { submitted++ })
		if err != nil || submitted != 1 || report.Confirmation != ab.WriteOSAccepted || report.ConfirmedBytes != len(payload) {
			t.Fatalf("report %+v, callbacks %d, error %v", report, submitted, err)
		}
		count, address, err := peer.ReadFromUDP(buffer[:])
		if err != nil || !bytes.Equal(buffer[:count], payload) {
			t.Fatalf("peer received %v: %v", buffer[:count], err)
		}
		if _, err := peer.WriteToUDP(buffer[:count], address); err != nil {
			t.Fatal(err)
		}
		count, err = socket.Read(buffer[:])
		if err != nil {
			t.Fatal(err)
		}
		driver.sink.Push(buffer[:count])
		select {
		case packet := <-packets:
			if !bytes.Equal(packet.Data, payload) {
				t.Fatalf("watch received %v", packet.Data)
			}
		case <-ctx.Done():
			t.Fatal(ctx.Err())
		}
	}
	if err := driver.sink.Disconnect(ab.DisconnectNetworkLost); err != nil {
		t.Fatal(err)
	}
	if err := ch.Close(); err != nil {
		t.Fatal(err)
	}
	if reason := ch.DisconnectReason(); reason == nil || reason.Kind != ab.DisconnectNetworkLost {
		t.Fatalf("terminal reason %+v", reason)
	}
	if driver.detached.Load() != 1 || driver.closeCount.Load() != 0 {
		t.Fatal("borrowed driver lifetime", driver.detached.Load(), driver.closeCount.Load())
	}
	driver.sink.Push([]byte("late"))
	if err := driver.sink.Disconnect(ab.DisconnectTransportError); !errors.Is(err, ab.ErrDisconnected) {
		t.Fatal(err)
	}
	if _, err := socket.Write([]byte("still owned")); err != nil {
		t.Fatal(err)
	}
}

func TestCustomTransferredOpenCleansUpFailureAndCancellation(t *testing.T) {
	failed := &externalDriver{attach: func() error { return ab.ErrPermission }}
	if _, err := ab.Open(context.Background(), ab.CustomEndpoint{
		Driver: failed, Ownership: ab.DriverTransferred,
	}); !errors.Is(err, ab.ErrPermission) {
		t.Fatal(err)
	}
	if failed.detached.Load() != 1 || failed.closeCount.Load() != 1 {
		t.Fatal("failed transfer did not detach and close")
	}
	if _, err := ab.Open(context.Background(), ab.CustomEndpoint{
		Driver: failed, Ownership: ab.DriverTransferred, Framing: ab.DriverFraming(99),
	}); !errors.Is(err, ab.ErrInvalidArg) {
		t.Fatal(err)
	}
	if failed.attachCount.Load() != 1 || failed.closeCount.Load() != 1 {
		t.Fatal("invalid options accepted ownership")
	}

	started, release := make(chan struct{}), make(chan struct{})
	late := &externalDriver{closed: make(chan struct{}), attach: func() error {
		close(started)
		<-release
		return nil
	}}
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	result := make(chan error, 1)
	go func() {
		_, err := ab.Open(ctx, ab.CustomEndpoint{Driver: late, Ownership: ab.DriverTransferred})
		result <- err
	}()
	select {
	case <-started:
	case <-time.After(3 * time.Second):
		close(release)
		t.Fatal("attach did not start")
	}
	cancel()
	select {
	case err := <-result:
		close(release)
		if !errors.Is(err, context.Canceled) {
			t.Fatal(err)
		}
	case <-time.After(3 * time.Second):
		close(release)
		t.Fatal("open did not return on cancellation")
	}
	select {
	case <-late.closed:
	case <-time.After(3 * time.Second):
		t.Fatal("late transfer was not closed")
	}
	if late.detached.Load() != 1 || late.closeCount.Load() != 1 || late.attachCount.Load() != 1 {
		t.Fatal("late transfer lifecycle")
	}
}

func TestCustomWriteReportsCancelledPrefixAndUnsubmittedSuffix(t *testing.T) {
	t.Run("unknown submission", func(t *testing.T) { testCustomWriteCutoff(t, false) })
	t.Run("observed submission", func(t *testing.T) { testCustomWriteCutoff(t, true) })
}

func testCustomWriteCutoff(t *testing.T, observed bool) {
	t.Helper()
	active, release := make(chan struct{}), make(chan struct{})
	attempts := 0
	driver := &externalDriver{write: func(payload []byte, control ab.DriverWriteControl) (ab.DriverWriteResult, error) {
		attempts++
		if attempts == 2 {
			if observed {
				control.Submitted()
			}
			close(active)
			<-release
			if !control.Cancelled() {
				return ab.DriverWriteResult{}, errors.New("driver did not observe cancellation")
			}
			return ab.DriverWriteResult{DeliveryUnknown: true}, context.Canceled
		}
		control.Submitted()
		return ab.DriverWriteResult{ConfirmedBytes: len(payload)}, nil
	}}
	ch, err := ab.Open(context.Background(), ab.CustomEndpoint{Driver: driver, ObservesSubmission: true})
	if err != nil {
		t.Fatal(err)
	}
	defer ch.Close()
	var finish sync.Once
	resume := func() { finish.Do(func() { close(release) }) }
	defer resume()
	type result struct {
		report ab.WriteReport
		err    error
	}
	done := make(chan result, 1)
	var submitted atomic.Bool
	go func() {
		report, err := ch.WriteReport(make([]byte, 130), func() { submitted.Store(true) }, ab.WriteOptions{Mode: ab.WriteChunked})
		done <- result{report, err}
	}()
	select {
	case <-active:
	case <-time.After(3 * time.Second):
		t.Fatal("second packet did not start")
	}
	if err := ch.CancelWrites(); err != nil {
		t.Fatal(err)
	}
	resume()
	select {
	case r := <-done:
		matchesUnknown := r.report.SubmittedUnknownBytes == nil
		if observed {
			matchesUnknown = r.report.SubmittedUnknownBytes != nil && *r.report.SubmittedUnknownBytes == 64
		}
		if !errors.Is(r.err, context.Canceled) || r.report.ConfirmedBytes != 64 || r.report.UnsubmittedBytes != 2 ||
			!matchesUnknown || submitted.Load() {
			t.Fatalf("report %+v, callback %v, error %v", r.report, submitted.Load(), r.err)
		}
	case <-time.After(3 * time.Second):
		t.Fatal("cancelled report did not return")
	}
	if attempts != 2 {
		t.Fatalf("expected the unsent suffix to stay queued, got %d attempts", attempts)
	}
}

type customGattDriver struct{ externalDriver }

const (
	customService = "0000ff00-0000-1000-8000-00805f9b34fb"
	customValue   = "0000ff02-0000-1000-8000-00805f9b34fb"
)

func (*customGattDriver) ProfileInfo() (ble.ProfileInfo, error) {
	return ble.ProfileInfo{ServiceUUID: customService, WriteUUID: customValue, WriteWithResponse: true}, nil
}
func (*customGattDriver) ReadCharacteristic(characteristic, service string, timeout time.Duration) ([]byte, error) {
	if characteristic != customValue || service != customService || timeout != time.Second {
		return nil, ab.ErrInvalidArg
	}
	return []byte{7, 9}, nil
}
func (*customGattDriver) MTU(*uint32) (ble.MTU, error) {
	att := uint32(65)
	return ble.MTU{ATTMTU: &att, EffectivePayload: 62}, nil
}
func (*customGattDriver) ObservesMTU() bool { return false }

func TestCustomGattUsesTypedCapability(t *testing.T) {
	channel, err := ab.Open(context.Background(), ab.CustomEndpoint{Driver: &customGattDriver{}})
	if err != nil {
		t.Fatal(err)
	}
	defer channel.Close()
	gatt, ok := channel.BLE()
	if !ok {
		t.Fatal("missing GATT capability")
	}
	profile, err := gatt.ProfileInfo()
	if err != nil || profile.ServiceUUID != customService || profile.WriteUUID != customValue || !profile.WriteWithResponse {
		t.Fatalf("profile %+v: %v", profile, err)
	}
	mtu, err := gatt.MTU()
	if err != nil || mtu.ATTMTU == nil || *mtu.ATTMTU != 65 || mtu.EffectivePayload != 62 {
		t.Fatalf("MTU %+v: %v", mtu, err)
	}
	data, err := gatt.ReadCharacteristic(context.Background(), "FF02", "FF00", time.Second)
	if err != nil || !bytes.Equal(data, []byte{7, 9}) {
		t.Fatal(data, err)
	}
	if _, err := gatt.WatchMTU(context.Background()); !errors.Is(err, ab.ErrUnsupported) {
		t.Fatal("unexpected observable MTU", err)
	}
}
