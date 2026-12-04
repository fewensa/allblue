package allblue_test

import (
	"context"
	"errors"
	"io"
	"net"
	"os"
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
