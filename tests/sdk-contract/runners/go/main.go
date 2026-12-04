package main

import (
	"bufio"
	"bytes"
	"context"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"os"
	"strconv"
	"strings"
	"time"

	ab "github.com/fewensa/allblue/go"
	"github.com/fewensa/allblue/go/hid"
	cfg "github.com/fewensa/allblue/go/net"
)

func must(err error) {
	if err != nil {
		panic(err)
	}
}
func equal[T comparable](got, want T) {
	if got != want {
		panic(fmt.Sprintf("got %v, want %v", got, want))
	}
}
func number(s string) int { n, err := strconv.Atoi(s); must(err); return n }
func payload(s string) []byte {
	if s == "-" {
		return []byte{}
	}
	b, err := hex.DecodeString(s)
	must(err)
	return b
}
func compare(got []byte, want string) {
	if !bytes.Equal(got, payload(want)) {
		panic(fmt.Sprintf("got %x, want %s", got, want))
	}
}
func duration(arg string) time.Duration { return time.Duration(number(arg)) * time.Millisecond }
func status(err error) int {
	var native *ab.Error
	switch {
	case err == nil:
		return 0
	case errors.As(err, &native):
		return int(native.Code)
	case errors.Is(err, ab.ErrTimeout):
		return -4
	case errors.Is(err, ab.ErrDisconnected), errors.Is(err, io.EOF), errors.Is(err, io.ErrClosedPipe):
		return -5
	default:
		panic(err)
	}
}
func receive[T any](ch <-chan T) T {
	select {
	case item, ok := <-ch:
		equal(ok, true)
		return item
	case <-time.After(time.Second):
		panic("subscription timed out")
	}
}

type watch struct {
	data   <-chan []byte
	cancel context.CancelFunc
}
type fixture struct {
	port    uint16
	packets <-chan ab.Packet
	devices <-chan ab.ALLBlueDevice
	stop    context.CancelFunc
	peer    peer
	ch      *ab.ALLBlueChannel
	hid     *hid.ALLBlueHidDevice
	watches map[string]watch
	states  <-chan ab.ConnectionState
	reports <-chan hid.Report
	closer  chan error
	elapsed time.Duration
}

func (f *fixture) finish() {
	if f.closer != nil {
		must(<-f.closer)
	}
	if f.stop != nil {
		f.stop()
	}
	f.peer.join()
	if f.ch != nil {
		must(f.ch.Close())
	} else if f.hid != nil {
		must(f.hid.Close())
	}
	f.peer.free()
}

var variants = []string{"", "InvalidArg", "NotFound", "Permission", "Timeout", "Disconnected", "PacketTooBig", "Unsupported", "Busy", "Io", "Internal", "Cancelled"}
var sentinels = []error{nil, ab.ErrInvalidArg, ab.ErrNotFound, ab.ErrPermission, ab.ErrTimeout, ab.ErrDisconnected, ab.ErrPacketTooBig, ab.ErrUnsupported, ab.ErrBusy}

func (f *fixture) execute(op string, a []string) {
	ch := f.ch
	switch op {
	case "OPEN_CHANNEL", "OPEN_CHANNEL_WITHOUT_FF03":
		f.ch = f.peer.open(number(a[0]), number(a[1]), number(a[2]), op == "OPEN_CHANNEL_WITHOUT_FF03")
	case "OPEN_TCP":
		const host = "127.0.0.1"
		channel, err := ab.Open(context.Background(), cfg.TcpEndpoint{
			Host: host, Port: uint16(number(a[0])), Bind: cfg.NetworkBinding{LocalIP: host},
		})
		must(err)
		f.ch = channel
	case "OPEN_ACCESS_TCP":
		ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
		defer cancel()
		endpoint := cfg.TcpEndpoint{
			Host: "127.0.0.1", Port: uint16(number(a[0])), Bind: cfg.NetworkBinding{LocalIP: "127.0.0.1"},
		}
		request := ab.OpenAccessRequest(endpoint)
		passive, err := ab.AccessStatus(ctx, request)
		must(err)
		defer passive.Close()
		equal(passive.Status, ab.AccessReady)
		equal(passive.Endpoint, ab.Endpoint(endpoint))
		prepared, err := ab.RequestAccess(ctx, request)
		must(err)
		defer prepared.Close()
		equal(prepared.Status, ab.AccessReady)
		equal(prepared.Endpoint, ab.Endpoint(endpoint))
		f.ch, err = ab.OpenWithOptions(ctx, prepared.Endpoint, ab.OpenOptions{Interactive: false})
		must(err)
	case "ASSERT_ACCESS_UNSUPPORTED":
		result, err := ab.RequestAccess(context.Background(), ab.SelectAccessRequest(cfg.TcpEndpoint{Host: "127.0.0.1", Port: 9}))
		must(err)
		defer result.Close()
		equal(result.Status, ab.AccessUnsupported)
		equal(result.Endpoint == nil, true)
	case "OPEN_UDP", "OPEN_MDNS", "OPEN_PROBE":
		const host = "127.0.0.1"
		f.port = uint16(number(a[0]))
		ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		f.stop = cancel
		if op == "OPEN_UDP" {
			ch, err := ab.Open(ctx, cfg.UdpEndpoint{RemoteHost: host, RemotePort: f.port})
			must(err)
			f.ch, f.packets = ch, ch.WatchPackets(ctx)
			break
		}
		opts := cfg.NetDiscoveryOptions{Bind: cfg.NetworkBinding{LocalIP: host}}
		if op == "OPEN_PROBE" {
			for _, q := range []byte{7, 8} {
				opts.UdpProbes = append(opts.UdpProbes, cfg.UdpProbeSpec{Host: host, Port: f.port,
					LocalPort: uint16(number(a[1])), Target: cfg.Unicast, Payload: []byte{q}, IntervalMS: 5000})
			}
		} else {
			opts.MdnsServiceTypes = []string{"_pdl-datastream._tcp"}
			opts.MdnsDestination = fmt.Sprintf("%s:%d", host, f.port)
		}
		devices, err := ab.DiscoverNet(ctx, opts)
		must(err)
		f.devices = devices
	case "ASSERT_DATAGRAM":
		item := receive(f.packets)
		equal(item.RemoteIP, "127.0.0.1")
		equal(item.RemotePort, f.port)
		compare(item.Data, a[0])
	case "ASSERT_PROBE_RESPONSE", "ASSERT_DNS_SD":
		device := receive(f.devices)
		equal(device.Net.Host, "127.0.0.1")
		equal(device.Net.Port, f.port)
		if op == "ASSERT_PROBE_RESPONSE" {
			compare(device.Net.RawProbeResponse, a[0])
		} else {
			name := string(payload(a[0]))
			equal(device.Name, name)
			equal(device.Net.ServiceInstanceName, name)
			equal(device.Net.Hostname, a[1])
			equal(device.Net.ServiceType, a[2])
			txt := make(map[string]string)
			for _, pair := range device.Net.TxtRecords {
				txt[pair.Key] = string(pair.Value)
			}
			equal(txt["id"], "176")
			equal(txt["mode"], "raw")
		}
	case "OPEN_RADIO":
		// The radio operations use their own public SDK entry point.
	case "ASSERT_WIFI_AP":
		i := number(a[0])
		aps, err := (ab.WifiHotspot{}).ScanAccessPoints(3000)
		must(err)
		point := aps[i]
		equal(point.SSID, fmt.Sprintf("Office-%d", i))
		equal(int(point.Security), number(a[2]))
		equal(point.BSSID, fmt.Sprintf("02:00:00:00:00:0%d", i))
		equal(int(*point.FrequencyMHz), number(a[1]))
		equal(int(point.Band), []int{1, 2, 3, 2}[i])
		if i == 3 {
			equal(int(*point.RSSIDBm), -60)
		} else {
			equal(point.RSSIDBm == nil, true)
		}
		equal(point.SeenTimestampMS == nil, true)
	case "ASSERT_WIFI_CURRENT":
		info, err := (ab.WifiHotspot{}).CurrentNetwork()
		must(err)
		equal(info.SSID, "Office-2")
		equal(info.BSSID, "02:00:00:00:00:02")
		equal(int(*info.FrequencyMHz), 5955)
		equal(int(info.Band), 3)
		equal(info.RSSIDBm == nil && info.SeenTimestampMS == nil, true)
	case "ASSERT_WIFI_CANCEL":
		ctx, cancel := context.WithCancel(context.Background())
		defer cancel()
		done := make(chan error, 1)
		go func() {
			_, err := (ab.WifiHotspot{}).ConnectContext(ctx, ab.WifiHotspotConfig{SSID: "Office-0", TimeoutMS: 5000})
			done <- err
		}()
		deadline := time.Now().Add(3 * time.Second)
		for {
			if _, err := os.Stat(os.Getenv("CONTRACT_WIFI_PENDING")); err == nil {
				break
			}
			equal(time.Now().Before(deadline), true)
			time.Sleep(5 * time.Millisecond)
		}
		cancel()
		err := receive(done)
		var native *ab.Error
		equal(errors.Is(err, context.Canceled) || (errors.As(err, &native) && int(native.Code) == number(a[0])), true)
	case "DELAY_READ":
		time.Sleep(duration(a[0]))
	case "OPEN_HID":
		f.hid = f.peer.openHID(number(a[0]))
	case "SCHEDULE_CLOSE":
		f.closer = make(chan error, 1)
		time.AfterFunc(duration(a[0]), func() { f.closer <- ch.Close() })
	case "WATCH_OPEN":
		ctx, cancel := context.WithCancel(context.Background())
		f.watches[a[0]] = watch{ch.Watch(ctx), cancel}
	case "WATCH_CLOSE":
		w := f.watches[a[0]]
		w.cancel()
		select {
		case _, ok := <-w.data:
			equal(ok, false)
		case <-time.After(time.Second):
			panic("watch did not stop")
		}
		delete(f.watches, a[0])
	case "WATCH_STATE_OPEN":
		f.states = ch.WatchState(context.Background())
	case "ASSERT_DISCONNECTED_EVENT":
		for receive(f.states) != ab.StateDisconnected {
		}
	case "ASSERT_WATCH_NEXT":
		compare(receive(f.watches[a[0]].data), a[1])
	case "CLEAR_READ_BUFFER":
		must(ch.ClearReadBuffer())
	case "ASSERT_TRY_READ":
		b := make([]byte, number(a[0]))
		n, err := ch.TryRead(b)
		must(err)
		compare(b[:n], a[1])
	case "ASSERT_READ", "ASSERT_READ_EXACT", "ASSERT_READ_STATUS", "ASSERT_EXACT_STATUS":
		b := make([]byte, number(a[0]))
		err := ch.SetReadDeadline(time.Now().Add(duration(a[1])))
		// A closed channel rejects deadlines too. Still exercise the requested read.
		if err != nil && !errors.Is(err, ab.ErrDisconnected) {
			panic(err)
		}
		n := len(b)
		if strings.Contains(op, "EXACT") {
			err = ch.ReadExact(b)
		} else {
			n, err = ch.Read(b)
		}
		if strings.HasSuffix(op, "STATUS") {
			equal(status(err), number(a[2]))
		} else {
			must(err)
			compare(b[:n], a[2])
		}
	case "ASSERT_CANCEL_PENDING":
		ctx, cancel := context.WithCancel(context.Background())
		defer cancel()
		done := make(chan error, 1)
		go func() { done <- ch.ReadExact(make([]byte, 1)) }()
		select {
		case err := <-done:
			panic(fmt.Sprintf("read completed before cancellation: %v", err))
		case <-time.After(duration(a[0])):
		}
		// Go streams interrupt a pending read through SetReadDeadline.
		interrupted := make(chan error, 1)
		context.AfterFunc(ctx, func() { interrupted <- ch.SetReadDeadline(time.Now()) })
		cancel()
		must(<-interrupted)
		select {
		case err := <-done:
			var native *ab.Error
			equal(errors.Is(err, ab.ErrTimeout) || (errors.As(err, &native) && native.Code == -11), true)
		case <-time.After(time.Second):
			panic("pending read ignored deadline")
		}
		must(ch.SetReadDeadline(time.Time{}))
	case "ASSERT_WIFI_BAND":
		bands := map[string]ab.WifiBand{"unknown": ab.BandUnknown, "2.4ghz": ab.Band2GHz, "5ghz": ab.Band5GHz, "6ghz": ab.Band6GHz}
		equal(ab.WifiBandFromFrequencyMHz(uint32(number(a[0]))), bands[a[1]])
	case "ASSERT_NET_TRANSPORT":
		equal(int(ab.TransportNet), number(a[0]))
	case "ASSERT_ELAPSED":
		if f.elapsed < duration(a[0]) || f.elapsed >= duration(a[1]) {
			panic(fmt.Sprintf("elapsed %v outside %v", f.elapsed, a))
		}
	case "ASSERT_WRITE", "ASSERT_WRITE_ERROR":
		err := ch.WriteWithMode(payload(a[0]), ab.WriteDefault)
		code := number(a[len(a)-1])
		equal(status(err), code)
		if op == "ASSERT_WRITE_ERROR" {
			var native *ab.Error
			equal(errors.As(err, &native), true)
			equal(native.Message != "", true)
			equal(variants[-code], a[1])
			if code == int(ab.ErrorCodeCancelled) {
				equal(errors.Is(err, context.Canceled), true)
			} else if -code < len(sentinels) {
				equal(errors.Is(err, sentinels[-code]), true)
			}
		}
	case "ASSERT_PACKET", "ASSERT_TX_EMPTY", "ASSERT_OUTPUT":
		rc, id, b := f.peer.packet(op == "ASSERT_OUTPUT")
		if op == "ASSERT_TX_EMPTY" {
			equal(rc, -4)
			return
		}
		equal(rc, 0)
		if op == "ASSERT_OUTPUT" {
			equal(id, number(a[0]))
		}
		compare(b, a[len(a)-1])
	case "SET_CUSTOM_FLOW":
		must(ch.SetCustomFlow(ab.CustomFlowConfig{InitialCredits: uint32(number(a[0])), InitialMTU: uint32(number(a[1])), ParsePacket: func(p []byte) ab.FlowDecision {
			var d ab.FlowDecision
			if len(p) > 0 {
				d.CreditDelta = int32(p[0])
			}
			if len(p) >= 3 {
				d.NewMTU = int32(p[1]) | int32(p[2])<<8
			}
			return d
		}}))
	case "UNSET_CUSTOM_FLOW":
		must(ch.SetCustomFlow(ab.CustomFlowConfig{}))
	case "ASSERT_CLOSE":
		must(ch.Close())
	case "HID_OUTPUT":
		b := payload(a[1])
		n, err := f.hid.WriteOutputReport(byte(number(a[0])), b)
		must(err)
		equal(n, len(b))
	case "ASSERT_INPUT", "ASSERT_INPUT_STATUS":
		b := make([]byte, number(a[0]))
		wait := time.Second
		if op == "ASSERT_INPUT_STATUS" {
			wait = duration(a[1])
		}
		id, n, err := f.hid.ReadInputReport(b, wait)
		if op == "ASSERT_INPUT_STATUS" {
			equal(status(err), number(a[2]))
		} else {
			must(err)
			equal(int(id), number(a[1]))
			compare(b[:n], a[2])
		}
	case "HID_SEND_FEATURE":
		must(f.hid.SendFeatureReport(byte(number(a[0])), payload(a[1])))
	case "ASSERT_FEATURE", "ASSERT_FEATURE_STATUS":
		b := make([]byte, 4096)
		n, err := f.hid.GetFeatureReport(byte(number(a[0])), b)
		if op == "ASSERT_FEATURE_STATUS" {
			equal(status(err), number(a[1]))
		} else {
			must(err)
			compare(b[:n], a[1])
		}
	case "HID_WATCH":
		f.reports = f.hid.WatchInputReports(context.Background())
	case "ASSERT_HID_WATCH":
		report := receive(f.reports)
		equal(int(report.ReportID), number(a[0]))
		compare(report.Payload, a[1])
	case "HID_CLEAR":
		must(f.hid.ClearReadBuffer())
	case "HID_CLOSE":
		must(f.hid.Close())
	default:
		f.peer.control(op, a)
	}
}

func main() {
	file, err := os.Open(os.Args[2])
	must(err)
	defer file.Close()
	scanner := bufio.NewScanner(file)
	var f *fixture
	var name, op string
	count := 0
	defer func() {
		if fail := recover(); fail != nil {
			panic(fmt.Sprintf("%s %s: %v", name, op, fail))
		}
	}()
	for scanner.Scan() {
		fields := strings.Fields(scanner.Text())
		op = fields[0]
		switch op {
		case "CASE":
			equal(f == nil, true)
			name = fields[1]
			count = 0
			f = &fixture{watches: make(map[string]watch)}
		case "END_CASE":
			f.finish()
			f = nil
			fmt.Printf("CONTRACT_PASS %s %s %d\n", os.Args[1], name, count)
		default:
			start := time.Now()
			f.execute(op, fields[1:])
			f.elapsed = time.Since(start)
			if strings.HasPrefix(op, "ASSERT_") {
				count++
			}
		}
	}
	must(scanner.Err())
	equal(f == nil, true)
}
