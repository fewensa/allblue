package allblue_test

import (
	"context"
	"errors"
	"io"
	"net"
	"os"
	"runtime"
	"strconv"
	"testing"
	"time"

	ab "github.com/fewensa/allblue/go"
	cfg "github.com/fewensa/allblue/go/net"
)

const host = "127.0.0.1"

func tcpPeer(t *testing.T) (*net.TCPListener, uint16) {
	t.Helper()
	l, err := net.ListenTCP("tcp4", &net.TCPAddr{IP: net.ParseIP(host)})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { l.Close() })
	l.SetDeadline(time.Now().Add(5 * time.Second))
	return l, uint16(l.Addr().(*net.TCPAddr).Port)
}
func udpPeer(t *testing.T) (*net.UDPConn, uint16) {
	t.Helper()
	l, err := net.ListenUDP("udp4", &net.UDPAddr{IP: net.ParseIP(host)})
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { l.Close() })
	l.SetDeadline(time.Now().Add(5 * time.Second))
	return l, uint16(l.LocalAddr().(*net.UDPAddr).Port)
}
func TestSharedHotspot(t *testing.T) {
	port := func(name string) uint16 {
		raw := os.Getenv(name)
		if raw == "" {
			t.Skip("requires scripts/test-hotspot-open.py")
		}
		n, err := strconv.ParseUint(raw, 10, 16)
		if err != nil {
			t.Fatal(err)
		}
		return uint16(n)
	}
	wifi := &ab.WifiHotspotConfig{SSID: "Printer"}
	tcp, err := ab.Open(context.Background(), cfg.TcpEndpoint{Host: host, Port: port("ALLBLUE_HOTSPOT_TCP_PORT"), WiFi: wifi}, ab.OpenOptions{Interactive: true})
	if err != nil {
		t.Fatal(err)
	}
	defer tcp.Close()
	udp, err := ab.Open(context.Background(), cfg.UdpEndpoint{RemoteHost: host, RemotePort: port("ALLBLUE_HOTSPOT_UDP_PORT"), WiFi: wifi})
	if err != nil {
		t.Fatal(err)
	}
	defer udp.Close()
	if _, err := tcp.Write([]byte("T")); err != nil {
		t.Fatal(err)
	}
	if err := tcp.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := udp.Write([]byte("U")); err != nil {
		t.Fatal(err)
	}
}

func TestHotspotAndBindingConflict(t *testing.T) {
	wifi := &ab.WifiHotspotConfig{SSID: "Printer"}
	bind := cfg.NetworkBinding{LocalIP: host}
	for _, ep := range []ab.Endpoint{
		cfg.TcpEndpoint{Host: host, Port: 9100, Bind: bind, WiFi: wifi},
		cfg.UdpEndpoint{RemoteHost: host, RemotePort: 9101, Bind: bind, WiFi: wifi},
	} {
		if _, err := ab.Open(context.Background(), ep); !errors.Is(err, ab.ErrInvalidArg) {
			t.Fatalf("expected conflicting hotspot and binding error, got %v", err)
		}
	}
}

func TestNetTCP(t *testing.T) {
	peer, port := tcpPeer(t)
	ch, err := ab.Open(context.Background(), cfg.TcpEndpoint{Host: host, Port: port, Bind: cfg.NetworkBinding{LocalIP: host}})
	if err != nil {
		t.Fatal(err)
	}
	defer ch.Close()
	conn, err := peer.Accept()
	if err != nil {
		t.Fatal(err)
	}
	defer conn.Close()
	info, err := ch.NetInfo()
	if err != nil || info.RemoteIP != host || info.RemotePort != port || info.LocalIP != host ||
		int(info.LocalPort) != conn.RemoteAddr().(*net.TCPAddr).Port {
		t.Fatalf("socket snapshot %+v: %v", info, err)
	}
	conn.SetDeadline(time.Now().Add(5 * time.Second))
	ch.SetDeadline(time.Now().Add(5 * time.Second))
	if _, err = ch.Write([]byte("ping")); err != nil {
		t.Fatal(err)
	}
	b := make([]byte, 4)
	if _, err = io.ReadFull(conn, b); err != nil || string(b) != "ping" {
		t.Fatal(b, err)
	}
	if _, err = conn.Write([]byte("pong")); err != nil {
		t.Fatal(err)
	}
	if err = ch.ReadExact(b); err != nil || string(b) != "pong" {
		t.Fatal(b, err)
	}
}
func TestCancelledHotspotConnect(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	_, err := (ab.WifiHotspot{}).ConnectContext(ctx, ab.WifiHotspotConfig{SSID: "test"})
	var native *ab.Error
	if !errors.As(err, &native) || native.Code != ab.ErrorCodeCancelled || !errors.Is(err, context.Canceled) {
		t.Fatalf("expected cancellation, got %v", err)
	}
}

func TestNetUDP(t *testing.T) {
	peer, port := udpPeer(t)
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	ch, err := ab.Open(ctx, cfg.UdpEndpoint{RemoteHost: host, RemotePort: port, MaxDatagramSize: 100})
	if err != nil {
		t.Fatal(err)
	}
	defer ch.Close()
	packets := ch.WatchPackets(ctx)
	if _, err := ch.Write([]byte("hello")); err != nil {
		t.Fatal(err)
	}
	var b [32]byte
	n, addr, err := peer.ReadFromUDP(b[:])
	if err != nil || string(b[:n]) != "hello" {
		t.Fatal(n, err)
	}
	for _, s := range []string{"a", "b\x00c"} {
		if _, err := peer.WriteToUDP([]byte(s), addr); err != nil {
			t.Fatal(err)
		}
		select {
		case packet := <-packets:
			if string(packet.Data) != s || packet.Kind != ab.PacketData || packet.RemoteIP != host || packet.RemotePort != port || packet.Source != peer.LocalAddr().String() {
				t.Fatal(packet)
			}
		case <-ctx.Done():
			t.Fatal(ctx.Err())
		}
	}
}
func discover(t *testing.T, o cfg.NetDiscoveryOptions) ab.ALLBlueDevice {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	o.Bind = cfg.NetworkBinding{LocalIP: host}
	devices, err := ab.DiscoverNet(ctx, o)
	if err != nil {
		t.Fatal(err)
	}
	select {
	case d, ok := <-devices:
		if !ok || d.Net == nil || d.Transport != ab.TransportNet {
			t.Fatal(d)
		}
		return d
	case <-ctx.Done():
		t.Fatal(ctx.Err())
	}
	panic("unreachable")
}
func TestNetTcpCandidate(t *testing.T) {
	_, port := tcpPeer(t)
	d := discover(t, cfg.NetDiscoveryOptions{TcpCandidates: []cfg.TcpCandidate{{Host: host, Port: port}}})
	ep, err := d.ToEndpoint()
	if err != nil || ep != (cfg.TcpEndpoint{Host: host, Port: port, Bind: d.Net.Bind}) {
		t.Fatal(ep, err)
	}
}
func TestNetUdpProbe(t *testing.T) {
	peer, port := udpPeer(t)
	go func() {
		var b [64]byte
		n, addr, err := peer.ReadFromUDP(b[:])
		if err == nil && string(b[:n]) == "q\x00?" {
			peer.WriteToUDP([]byte("r\x00!"), addr)
		}
	}()
	d := discover(t, cfg.NetDiscoveryOptions{UdpProbes: []cfg.UdpProbeSpec{{Host: host, Port: port, Target: cfg.Unicast, Payload: []byte("q\x00?"), IntervalMS: 50}}})
	ep, err := d.ToEndpoint()
	if err != nil || ep != (cfg.UdpEndpoint{RemoteHost: host, RemotePort: port, Bind: d.Net.Bind}) || string(d.Net.RawProbeResponse) != "r\x00!" {
		t.Fatal(d, ep, err)
	}
}

func TestNetBoundFallbacks(t *testing.T) {
	ctx, cancel := context.WithTimeout(context.Background(), 4*time.Second)
	defer cancel()
	links, err := cfg.Interfaces(ctx)
	if err != nil {
		t.Fatal(err)
	}
	var selected cfg.NetworkBinding
	for _, row := range links {
		if row.Bind.LocalIP == host && row.Kind == cfg.InterfaceLoopback && row.PrefixLen <= 32 {
			selected = row.Bind
			break
		}
	}
	if selected.InterfaceIndex == 0 {
		t.Fatal("missing loopback address")
	}
	first, firstPort := udpPeer(t)
	second, secondPort := udpPeer(t)
	late, latePort := udpPeer(t)
	opts := cfg.NetDiscoveryOptions{Bind: selected, StopUDPOnFirstMatch: true,
		Filter: func(n cfg.NetDetail) bool { return string(n.RawProbeResponse) == "valid" }}
	for i, port := range []uint16{firstPort, secondPort, latePort} {
		opts.UdpProbes = append(opts.UdpProbes, cfg.UdpProbeSpec{
			Target: cfg.HostSweep, Host: "127.0.0.1/32", Port: port, Payload: []byte("query"),
			IntervalMS: 100, StartAfterMS: []uint32{0, 100, 800}[i], MaxHosts: 1})
	}
	devices, err := cfg.DiscoverWithOptions(ctx, opts, ab.DiscoverOptions{Interactive: true})
	if err != nil {
		t.Fatal(err)
	}
	var b [32]byte
	for i, peer := range []*net.UDPConn{first, second} {
		n, from, err := peer.ReadFromUDP(b[:])
		if err != nil || string(b[:n]) != "query" {
			t.Fatal(n, err)
		}
		if _, err := peer.WriteToUDP([]byte([]string{"wrong", "valid"}[i]), from); err != nil {
			t.Fatal(err)
		}
	}
	device, ok := <-devices
	if !ok || device.Net == nil || device.Net.Port != secondPort {
		t.Fatal(device, ok)
	}
	if _, ok := <-devices; ok || ctx.Err() != nil {
		t.Fatal("discovery did not complete after acceptance", ctx.Err())
	}
	late.SetReadDeadline(time.Now().Add(900 * time.Millisecond))
	if _, _, err := late.ReadFromUDP(b[:]); err == nil || !errors.Is(err, os.ErrDeadlineExceeded) {
		t.Fatal("late fallback", err)
	}
}

func TestNetAsyncDiscoveryError(t *testing.T) {
	if runtime.GOOS != "linux" {
		t.Skip("Linux rejects UDP sends to port zero")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	failures := make(chan error, 1)
	stream, err := cfg.Discover(ctx, cfg.NetDiscoveryOptions{
		Bind: cfg.NetworkBinding{LocalIP: host}, OnError: func(err error) { failures <- err },
		UdpProbes: []cfg.UdpProbeSpec{{Target: cfg.Unicast, Host: host, Port: 0, Payload: []byte("q"), IntervalMS: 1000}},
	})
	if err != nil {
		t.Fatal(err)
	}
	select {
	case err := <-failures:
		if !errors.Is(err, ab.ErrInvalidArg) {
			t.Fatal(err)
		}
	case <-ctx.Done():
		t.Fatal(ctx.Err())
	}
	if _, ok := <-stream; ok || ctx.Err() != nil {
		t.Fatal("stream did not complete")
	}
}

func TestNetProcessLease(t *testing.T) {
	ctx := context.Background()
	cfgWifi := cfg.WifiHotspotConfig{SSID: "Station"}
	selected := cfg.NetworkBinding{NetworkHandle: 42}
	_, err := cfg.AcquireProcessNetwork(ctx, cfg.ProcessNetworkTarget{Binding: &selected, Wifi: &cfgWifi})
	if !errors.Is(err, ab.ErrInvalidArg) {
		t.Fatal(err)
	}
	if runtime.GOOS != "android" {
		for _, target := range []cfg.ProcessNetworkTarget{{Binding: &selected}, {Wifi: &cfgWifi, Interactive: true}} {
			if lease, err := cfg.AcquireProcessNetwork(ctx, target); lease != nil || !errors.Is(err, ab.ErrUnsupported) {
				t.Fatal(lease, err)
			}
		}
	}
	cancelled, cancel := context.WithCancel(ctx)
	cancel()
	if _, err := cfg.AcquireProcessNetwork(cancelled, cfg.ProcessNetworkTarget{Wifi: &cfgWifi}); !errors.Is(err, context.Canceled) {
		t.Fatal(err)
	}
}

func TestTCPStateCarriesFirstReasonAfterFree(t *testing.T) {
	peer, port := tcpPeer(t)
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	ch, err := ab.Open(ctx, cfg.TcpEndpoint{Host: host, Port: port})
	if err != nil {
		t.Fatal(err)
	}
	defer ch.Close()
	if r := ch.DisconnectReason(); r != nil {
		t.Fatal(r)
	}
	states := ch.WatchState(ctx)
	conn, err := peer.Accept()
	if err != nil {
		t.Fatal(err)
	}
	conn.Close()
	seen := 0
	for s := range states {
		if s == ab.StateDisconnected {
			seen++
			if r := ch.DisconnectReason(); r == nil || r.Kind != ab.DisconnectPeerClosed {
				t.Fatalf("reason at EOF: %+v", r)
			}
		}
	}
	if seen != 1 {
		t.Fatalf("got %d terminal events", seen)
	}
	if err := ch.Close(); err != nil {
		t.Fatal(err)
	}
	if r := ch.DisconnectReason(); r == nil || r.Kind != ab.DisconnectPeerClosed {
		t.Fatalf("reason after close: %+v", r)
	}
}

func TestUDPWriteReportRetainsCancellationAndNextDatagram(t *testing.T) {
	peer, port := udpPeer(t)
	ch, err := ab.Open(context.Background(), cfg.UdpEndpoint{RemoteHost: host, RemotePort: port, MaxDatagramSize: 8})
	if err != nil {
		t.Fatal(err)
	}
	defer ch.Close()
	calls := 0
	report, err := ch.WriteReport([]byte("one"), func() {
		calls++
		if err := ch.CancelWrites(); err != nil {
			panic(err)
		}
	})
	if !errors.Is(err, context.Canceled) || report.Outcome != ab.WriteCancelled || report.ConfirmedBytes != 3 ||
		!report.ObservesSubmission || calls != 1 || report.Confirmation != ab.WriteOSAccepted {
		t.Fatalf("cancel: %+v %v", report, err)
	}
	failed, err := ch.WriteReport(make([]byte, 9), nil)
	if !errors.Is(err, ab.ErrPacketTooBig) || failed.UnsubmittedBytes != 9 || failed.Outcome != ab.WriteFailure {
		t.Fatalf("oversize: %+v %v", failed, err)
	}
	fresh, err := ch.WriteReport([]byte("two"), nil)
	if err != nil || fresh.Outcome != ab.WriteSuccess || fresh.ConfirmedBytes != 3 {
		t.Fatalf("fresh: %+v %v", fresh, err)
	}
	for _, want := range []string{"one", "two"} {
		var b [32]byte
		n, _, err := peer.ReadFromUDP(b[:])
		if err != nil || string(b[:n]) != want {
			t.Fatalf("received %q %v", b[:n], err)
		}
	}
	if err := ch.Close(); err != nil {
		t.Fatal(err)
	}
	if r := ch.DisconnectReason(); r == nil || r.Kind != ab.DisconnectLocalClose {
		t.Fatal(r)
	}
}
