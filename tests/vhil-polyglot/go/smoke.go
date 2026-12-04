package main

import (
	"bytes"
	"context"
	blue "github.com/fewensa/allblue/go"
	"github.com/fewensa/allblue/go/ble"
	"github.com/fewensa/allblue/go/classic"
	"github.com/fewensa/allblue/go/hid"
	"github.com/fewensa/allblue/go/serial"
	"github.com/fewensa/allblue/go/usb"
	"os"
	"strconv"
	"time"
)

func check(err error) {
	if err != nil {
		panic(err)
	}
}
func require(ok bool, message string) {
	if !ok {
		panic(message)
	}
}

func id(key string) uint16 {
	v, err := strconv.ParseUint(os.Getenv(key), 10, 16)
	check(err)
	return uint16(v)
}

func bus(ctx context.Context, kind string) {
	if kind == "hid" {
		devices, err := hid.Devices(func(d hid.Info) bool {
			return d.VID == id("VHIL_HID_VID") && d.PID == id("VHIL_HID_PID")
		})
		check(err)
		require(len(devices) == 1, "expected one HID twin")
		dev, err := hid.Open(devices[0])
		check(err)
		defer dev.Close()
		data := bytes.Repeat([]byte{0x53}, 64)
		n, err := dev.WriteOutputReport(0, data)
		check(err)
		require(n == len(data), "output size")
		reply := make([]byte, 64)
		report, n, err := dev.ReadInputReport(reply, 5*time.Second)
		check(err)
		require(report == 0 && n == 64 && bytes.Equal(reply, data), "HID input")
		return
	}
	var ep blue.Endpoint
	mode := blue.WriteDefault
	switch kind {
	case "ble":
		ep = ble.Endpoint{DeviceID: os.Getenv("VHIL_BLE_ADDR")}
		mode = blue.WriteIvtFF03
	case "spp":
		var channel uint64
		if n := os.Getenv("VHIL_RFCOMM_CHANNEL"); n != "" {
			var err error
			channel, err = strconv.ParseUint(n, 10, 8)
			if err != nil {
				panic(err)
			}
		}
		ep = classic.Endpoint{DeviceID: os.Getenv("VHIL_SPP_ADDR"), RFCOMMChannel: uint8(channel)}
	case "usb":
		ep = usb.Endpoint{VID: id("VHIL_USB_VID"), PID: id("VHIL_USB_PID"), InterfaceNumber: -1}
	}
	ch, err := blue.Open(ctx, ep)
	check(err)
	defer ch.Close()
	check(ch.SetDeadline(time.Now().Add(5 * time.Second)))
	data := []byte{0, 83, 255}
	check(ch.WriteWithMode(data, mode))
	reply := make([]byte, 3)
	check(ch.ReadExact(reply))
	require(bytes.Equal(reply, data), "bus echo")
}

func main() {
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	if kind := os.Getenv("VHIL_CASE"); kind != "serial" {
		bus(ctx, kind)
		return
	}
	filter := func(device blue.ALLBlueDevice) bool {
		ep, err := device.ToEndpoint()
		check(err)
		require(ep.EndpointKind() == blue.TransportSerial, "endpoint kind")
		return false
	}
	devices, err := blue.Devices(blue.TransportSerial, filter)
	check(err)
	require(len(devices) == 0, "serial predicate")
	_, err = blue.Discover(ctx, blue.TransportSerial, filter)
	check(err)
	reports, err := hid.Devices(func(hid.Info) bool { return false })
	check(err)
	require(len(reports) == 0, "HID predicate")
	ch, err := blue.Open(ctx, serial.Endpoint{Path: os.Getenv("VHIL_PTY_PATH"), BaudRate: 115200})
	check(err)
	defer ch.Close()
	check(ch.SetDeadline(time.Now().Add(5 * time.Second)))
	require(ch.State() == blue.StateConnected && ch.MaxPacketSize() > 0, "channel state")
	watch := ch.Watch(ctx)
	ch.WatchState(ctx)
	_, err = ch.Write([]byte{0xa5})
	check(err)
	require(bytes.Equal(<-watch, []byte{0xa5}), "marker")
	check(ch.ClearReadBuffer())
	buf := make([]byte, 256)
	n, err := ch.TryRead(buf)
	check(err)
	require(n == 0, "clear")
	payload := make([]byte, 256)
	for i := range payload {
		payload[i] = byte(i)
	}
	require(blue.WriteCustomFlow == 1000, "mode")
	check(ch.SetCustomFlow(blue.CustomFlowConfig{InitialCredits: 256, InitialMTU: 64,
		ParsePacket: func([]byte) blue.FlowDecision { return blue.FlowDecision{} }}))
	check(ch.WriteWithMode(payload, blue.WriteCustomFlow))
	n, err = ch.Read(buf[:1])
	check(err)
	require(n == 1, "read")
	check(ch.ReadExact(buf[1:]))
	require(bytes.Equal(buf, payload), "pull bytes")
	var copy []byte
	for len(copy) < len(payload) {
		packet, ok := <-watch
		require(ok, "watch closed")
		copy = append(copy, packet...)
	}
	require(bytes.Equal(copy, payload), "watch bytes")
}
