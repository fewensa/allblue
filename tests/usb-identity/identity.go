package main

import (
	"bytes"
	"context"
	"errors"
	blue "github.com/fewensa/allblue/go"
	"strings"
	"time"
)

func check(err error) {
	if err != nil {
		panic(err)
	}
}
func main() {
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	watcher, err := blue.WatchUsbHotplug()
	check(err)
	defer watcher.Close()
	for _, kind := range []blue.UsbHotplugKind{blue.UsbAttached, blue.UsbPermissionGranted, blue.UsbDetached} {
		event, err := watcher.Next(ctx)
		check(err)
		u := event.Device.Usb
		if event.Kind != kind || event.Device.ID != "attachment-a" || u.DeviceName != "/dev/bus/usb/001/004" ||
			len(u.Interfaces) != 1 || u.Interfaces[0].ClassCode != 7 || (u.SerialNumber == "") != (kind == blue.UsbAttached) {
			panic("wrong Android USB event")
		}
	}
	rows, err := blue.Devices(blue.TransportUsb, nil)
	check(err)
	if len(rows) != 2 {
		panic("expected two USB interfaces")
	}
	for _, tag := range []byte{'A', 'B'} {
		key := "&" + strings.Repeat(string(tag), 3) + "&"
		var ep blue.Endpoint
		for _, row := range rows {
			if strings.Contains(row.ID, key) {
				ep, err = row.ToEndpoint()
				check(err)
			}
		}
		ch, err := blue.Open(ctx, ep)
		check(err)
		func() {
			defer ch.Close()
			check(ch.WriteWithMode([]byte{0x53}, blue.WriteDefault))
			var reply [1]byte
			check(ch.SetDeadline(time.Now().Add(2 * time.Second)))
			check(ch.ReadExact(reply[:]))
			if !bytes.Equal(reply[:], []byte{tag}) {
				panic("wrong USB interface")
			}
		}()
		if tag == 'A' {
			ch, err = blue.Open(ctx, ep)
			if err == nil {
				ch.Close()
				panic("stale selector opened")
			}
			if !errors.Is(err, blue.ErrNotFound) {
				panic(err)
			}
		}
	}
}
