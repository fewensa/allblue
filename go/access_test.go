package allblue_test

import (
	"context"
	"net"
	"testing"
	"time"

	"github.com/fewensa/allblue/go"
	allbluenet "github.com/fewensa/allblue/go/net"
)

func TestAccessKeepsExactEndpoint(t *testing.T) {
	listener, err := net.ListenTCP("tcp4", &net.TCPAddr{IP: net.IPv4(127, 0, 0, 1)})
	if err != nil {
		t.Fatal(err)
	}
	defer listener.Close()
	ctx, stop := context.WithTimeout(context.Background(), 3*time.Second)
	defer stop()
	ep := allbluenet.TcpEndpoint{Host: "127.0.0.1", Port: uint16(listener.Addr().(*net.TCPAddr).Port), ReadBufferCapacity: 32}
	request := allblue.OpenAccessRequest(ep)
	status, err := allblue.AccessStatus(ctx, request)
	if err != nil || status.Status != allblue.AccessReady || status.Endpoint != ep {
		t.Fatalf("passive status = %+v, %v", status, err)
	}
	prepared, err := allblue.RequestAccess(ctx, request)
	if err != nil || prepared.Status != allblue.AccessReady || prepared.Endpoint != ep {
		t.Fatalf("prepared = %+v, %v", prepared, err)
	}
	channel, err := allblue.OpenWithOptions(ctx, prepared.Endpoint, allblue.OpenOptions{Interactive: false})
	if err != nil {
		t.Fatal(err)
	}
	defer channel.Close()
	peer, err := listener.AcceptTCP()
	if err != nil {
		t.Fatal(err)
	}
	defer peer.Close()
	if _, err := channel.Write([]byte{0x41}); err != nil {
		t.Fatal(err)
	}
	peer.SetReadDeadline(time.Now().Add(time.Second))
	var data [1]byte
	if n, err := peer.Read(data[:]); n != 1 || err != nil || data[0] != 0x41 {
		t.Fatalf("read = %d, %v, %x", n, err, data)
	}
	unsupported, err := allblue.RequestAccess(ctx, allblue.SelectAccessRequest(ep))
	if err != nil || unsupported.Status != allblue.AccessUnsupported || unsupported.Endpoint != nil {
		t.Fatalf("selection = %+v, %v", unsupported, err)
	}
}

func TestAccessContext(t *testing.T) {
	resolved := allblue.DiscoverAccessRequest(allblue.TransportNet)
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	canceled, err := allblue.RequestAccess(ctx, resolved)
	if err != nil || canceled.Status != allblue.AccessCancelled || canceled.Endpoint != nil {
		t.Fatalf("canceled = %+v, %v", canceled, err)
	}
	expired, stop := context.WithDeadline(context.Background(), time.Now().Add(-time.Second))
	defer stop()
	timedOut, err := allblue.RequestAccess(expired, resolved)
	if err != nil || timedOut.Status != allblue.AccessTimeout || timedOut.Endpoint != nil {
		t.Fatalf("expired = %+v, %v", timedOut, err)
	}
}

func TestLocalNetworkAccessOutsideAnAppHost(t *testing.T) {
	request := allblue.LocalNetworkAccessRequest()
	for _, access := range []func(context.Context, allblue.AccessRequest) (allblue.AccessResult, error){allblue.AccessStatus, allblue.RequestAccess} {
		result, err := access(context.Background(), request)
		if err != nil || result.Status != allblue.AccessUnsupported || result.Endpoint != nil {
			t.Fatalf("local network access = %+v, %v", result, err)
		}
		if err := result.Close(); err != nil {
			t.Fatal(err)
		}
	}
}
