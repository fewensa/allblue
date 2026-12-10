package allblue_test

import (
	"bytes"
	"context"
	"encoding/hex"
	"errors"
	"os"
	"reflect"
	"strings"
	"testing"
	"time"

	ab "github.com/fewensa/allblue/go"
	"github.com/fewensa/allblue/go/ble"
)

func TestInvalidBLEOptions(t *testing.T) {
	for _, ep := range []ble.Endpoint{{PreferredMTU: 22}, {PreferredMTU: 518}, {InterChunkDelay: -1}, {WriteStallTimeout: -1}} {
		ep.DeviceID = "fixture"
		if _, err := ab.Open(context.Background(), ep); !errors.Is(err, ab.ErrInvalidArg) {
			t.Fatalf("open %v: %v", ep, err)
		}
	}
}

func TestBluezBLEConsumer(t *testing.T) {
	id := os.Getenv("ALLBLUE_FIXTURE_BLE_ID")
	if id == "" {
		t.Skip("requires private ble_sdk_fixture")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	state, err := ble.GetAdapterState(ctx)
	if err != nil || state != ble.StateOn {
		t.Fatalf("state %v: %v", state, err)
	}
	watch, stop := context.WithCancel(ctx)
	states, err := ble.WatchAdapterState(watch)
	if err != nil {
		t.Fatal(err)
	}
	if got := <-states; got != state {
		t.Fatalf("unexpected state %v", got)
	}
	stop()
	if _, ok := <-states; ok {
		t.Fatal("state observer still active")
	}
	devices, err := ab.Devices(ab.TransportBle, nil)
	if err != nil || len(devices) != 1 {
		t.Fatalf("devices: %v %v", devices, err)
	}
	d := devices[0]
	if d.ID != id || d.Name != "Sample device" || d.Ble == nil || d.Ble.LocalName == nil || *d.Ble.LocalName != "Broadcast name" ||
		d.Ble.Address == nil || *d.Ble.Address != id || d.Ble.TxPowerDBm == nil || *d.Ble.TxPowerDBm != -12 ||
		!bytes.Equal(d.Ble.ServiceData["180f"], []byte{0, 100}) ||
		!reflect.DeepEqual(d.Ble.ManufacturerRecords, []ble.ManufacturerRecord{{CompanyID: 42, Data: []byte{1, 2, 3}}}) {
		t.Fatalf("unexpected BLE detail %+v", d.Ble)
	}
	scan, stopScan := context.WithCancel(ctx)
	stream, err := ab.Discover(scan, ab.TransportBle, nil)
	if err != nil {
		t.Fatal(err)
	}
	seen := <-stream
	stopScan()
	for range stream {
	}
	if seen.ID != d.ID || seen.Name != d.Name || !reflect.DeepEqual(seen.Ble, d.Ble) {
		t.Fatalf("live device %+v", seen)
	}
	out, err := d.ToEndpoint()
	if err != nil {
		t.Fatal(err)
	}
	ep := out.(ble.Endpoint)
	ep.InterChunkDelay = time.Millisecond * 8
	ep.PreferredMTU = 247
	ep.OverrideChunkSize = 2
	ep.ProfileCandidates = []ble.ProfileCandidate{{Service: ble.Prefix("0000ff00"), Write: ble.Pattern("0000ff02-*")}}
	ch, err := ab.Open(ctx, ep)
	if err != nil {
		t.Fatal(err)
	}
	defer ch.Close()
	for _, response := range []bool{true, false} {
		submitted := 0
		report, err := ch.WriteReport([]byte("T"), func() { submitted++ }, ab.WriteOptions{
			Mode: ab.WriteSinglePacket, CharacteristicUUID: "ff02", WithResponse: &response,
		})
		level := ab.WriteOSAccepted
		calls := 1
		if response {
			level = ab.WritePeerAcknowledged
			calls = 0
		}
		if err != nil || report.Confirmation != level || report.ConfirmedBytes != 1 || submitted != calls {
			t.Fatalf("targeted report %+v, callback count %d, error %v", report, submitted, err)
		}
	}
	b, ok := ch.BLE()
	if !ok {
		t.Fatal("expected BLE capability")
	}
	info, err := b.ProfileInfo()
	if err != nil || !strings.HasPrefix(info.WriteUUID, "0000ff02-") || info.WriteWithResponse {
		t.Fatalf("profile %+v %v", info, err)
	}
	data, err := b.ReadCharacteristic(ctx, "ff04", "", time.Second)
	if err != nil || !bytes.Equal(data, []byte{1, 2, 3}) {
		t.Fatalf("status %x %v", data, err)
	}
	if _, err = b.ReadCharacteristic(ctx, "1111", "ff00", time.Second); !errors.Is(err, ab.ErrNotFound) {
		t.Fatalf("missing attribute: %v", err)
	}
	mtu, err := b.MTU()
	if err != nil || mtu.EffectivePayload != 2 {
		t.Fatalf("limits %+v %v", mtu, err)
	}
	limits, err := b.WatchMTU(ctx)
	if err != nil {
		t.Fatal(err)
	}
	if first := <-limits; !reflect.DeepEqual(first, mtu) {
		t.Fatal(first)
	}
	if _, err := ch.Write([]byte("abcde")); err != nil {
		t.Fatal(err)
	}
	if err := ch.Close(); err != nil {
		t.Fatal(err)
	}
	select {
	case _, ok := <-limits:
		if ok {
			t.Fatal("unexpected limit update")
		}
	case <-ctx.Done():
		t.Fatal("limit observer did not close")
	}
}

func TestBluezIVTSuffix(t *testing.T) {
	id := os.Getenv("ALLBLUE_FIXTURE_BLE_ID")
	if id == "" {
		t.Skip("requires private ble_sdk_fixture")
	}
	readPackets := func() []string {
		data, err := os.ReadFile(os.Getenv("ALLBLUE_FIXTURE_BLE_PACKETS"))
		if err != nil {
			t.Fatal(err)
		}
		return strings.Fields(string(data))
	}
	for _, fallback := range []bool{false, true} {
		ep := ble.Endpoint{DeviceID: id, Profile: ble.ProfileIvtFF00, WriteMode: ab.WriteIvtFF03, OverrideChunkSize: 2,
			WriteStallTimeout: time.Millisecond * 60, IVTFallbackOnCreditTimeout: fallback}
		ch, err := ab.Open(context.Background(), ep)
		if err != nil {
			t.Fatal(err)
		}
		prior := len(readPackets())
		payload := []byte("abcdefghijklmnopq")
		_, err = ch.Write(payload)
		closeErr := ch.Close()
		if closeErr != nil || fallback && err != nil || !fallback && !errors.Is(err, ab.ErrTimeout) {
			t.Fatalf("fallback=%v write=%v close=%v", fallback, err, closeErr)
		}
		if !fallback {
			payload = payload[:14]
		}
		actual := readPackets()[prior:]
		var expected []string
		for len(payload) > 0 {
			n := min(len(payload), 2)
			expected = append(expected, hex.EncodeToString(payload[:n]))
			payload = payload[n:]
		}
		if !reflect.DeepEqual(expected, actual) {
			t.Fatalf("expected %v, got %v", expected, actual)
		}
	}
}
