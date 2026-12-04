// Package hid discovers and opens report-oriented HID devices.
package hid

import (
	"context"
	"time"

	native "github.com/fewensa/allblue/go/internal/ffi/hid"
	"github.com/fewensa/allblue/go/internal/lifetime"
	"github.com/fewensa/allblue/go/internal/model"
)

type Info = native.Info
type Report = native.Report
type Error = model.Error

var ErrDisconnected = model.ErrDisconnected

type Device struct {
	raw   *native.Device
	owner *lifetime.Owner
}
type ALLBlueHidDevice = Device

func Devices(filter func(Info) bool) ([]Info, error) {
	items, err := native.Devices()
	if err != nil || filter == nil {
		return items, err
	}
	out := make([]Info, 0, len(items))
	for _, d := range items {
		if filter(d) {
			out = append(out, d)
		}
	}
	return out, nil
}

func Discover(ctx context.Context, filter func(Info) bool) (<-chan Info, error) {
	events, _, err := DiscoverWithErrors(ctx, filter)
	return events, err
}

func Open(d Info) (*Device, error) {
	id := d.ID
	if id == "" {
		id = d.Path
	}
	raw, err := native.Open(id)
	if err != nil {
		return nil, err
	}
	return newDevice(raw), nil
}

func newDevice(raw *native.Device) *Device { return &Device{raw: raw, owner: lifetime.New()} }
func (d *Device) WriteOutputReport(id byte, p []byte) (int, error) {
	if !d.owner.Start() {
		return 0, ErrDisconnected
	}
	defer d.owner.End()
	return d.raw.Write(id, p)
}

// ReadInputReport polls for a zero timeout and waits indefinitely for a negative timeout.
func (d *Device) ReadInputReport(p []byte, timeout time.Duration) (byte, int, error) {
	if !d.owner.Start() {
		return 0, 0, ErrDisconnected
	}
	defer d.owner.End()
	ms := int64(-1)
	if timeout == 0 {
		ms = 0
	} else if timeout > 0 {
		ms = 1 + int64((timeout-1)/time.Millisecond)
	}
	return d.raw.Read(p, ms)
}

func (d *Device) ClearReadBuffer() error {
	if !d.owner.Start() {
		return ErrDisconnected
	}
	defer d.owner.End()
	return d.raw.Clear()
}

func (d *Device) SendFeatureReport(id byte, p []byte) error {
	if !d.owner.Start() {
		return ErrDisconnected
	}
	defer d.owner.End()
	return d.raw.Send(id, p)
}

func (d *Device) GetFeatureReport(id byte, p []byte) (int, error) {
	if !d.owner.Start() {
		return 0, ErrDisconnected
	}
	defer d.owner.End()
	return d.raw.Get(id, p)
}

func (d *Device) WatchInputReports(ctx context.Context) <-chan Report {
	return lifetime.Subscribe(ctx, d.owner, nil, d.raw.Watch)
}

func (d *Device) Close() error { return d.owner.Close(d.raw.Close, d.raw.Free) }
