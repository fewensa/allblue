package allblue

import (
	"errors"
	"testing"
)

func TestChannelAlias(t *testing.T) {
	channel, _ := loop(t)
	var alias *ALLBlueChannel = channel
	if alias != channel {
		t.Fatal("channel alias changed the handle")
	}
}

func TestEmptyConfigUninstallsCustomFlow(t *testing.T) {
	channel, push := loop(t)
	calls := 0
	config := CustomFlowConfig{ParsePacket: func([]byte) FlowDecision {
		calls++
		return FlowDecision{}
	}}
	if err := channel.SetCustomFlow(config); err != nil {
		t.Fatal(err)
	}
	for _, invalid := range []CustomFlowConfig{{InitialMTU: 64}, {InitialCredits: 1}} {
		if err := channel.SetCustomFlow(invalid); !errors.Is(err, ErrInvalidArg) {
			t.Fatalf("config without parser returned %v, want ErrInvalidArg", err)
		}
	}
	push([]byte{1})
	if calls != 1 {
		t.Fatalf("installed parser received %d packets, want 1", calls)
	}
	if err := channel.SetCustomFlow(CustomFlowConfig{}); err != nil {
		t.Fatalf("clear installed flow: %v", err)
	}
	push([]byte{2})
	if calls != 1 {
		t.Fatal("cleared parser received another packet")
	}
}

func TestSupportedTransports(t *testing.T) {
	available := SupportedTransports()
	if len(available) == 0 || !SupportsTransport(TransportAll) || !SupportsTransport(TransportNet) {
		t.Fatalf("full build returned %v", available)
	}
	for _, kind := range available {
		if kind == TransportAll || !SupportsTransport(kind) {
			t.Errorf("unexpected transport %v", kind)
		}
	}
}
