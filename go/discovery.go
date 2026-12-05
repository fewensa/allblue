package allblue

import (
	"context"

	"github.com/fewensa/allblue/go/ble"
	"github.com/fewensa/allblue/go/classic"
	"github.com/fewensa/allblue/go/internal/ffi"
	"github.com/fewensa/allblue/go/internal/lifetime"
	"github.com/fewensa/allblue/go/internal/model"
	"github.com/fewensa/allblue/go/serial"
	"github.com/fewensa/allblue/go/usb"
)

type Transport = model.Transport

const (
	TransportAll     Transport = 0
	TransportBle               = model.Ble
	TransportClassic           = model.Classic
	TransportUsb               = model.USB
	TransportSerial            = model.Serial
	TransportNet               = model.Net
)

// SupportedTransports returns the concrete transports in the linked ALLBlue library.
func SupportedTransports() []Transport {
	mask := ffi.SupportedTransportMask()
	result := make([]Transport, 0, 5)
	for transport := TransportBle; transport <= TransportNet; transport++ {
		if mask&(1<<transport) != 0 {
			result = append(result, transport)
		}
	}
	return result
}

// SupportsTransport reports transport support without requesting host permissions.
func SupportsTransport(transport Transport) bool {
	mask := ffi.SupportedTransportMask()
	if transport == TransportAll {
		return mask != 0
	}
	return transport >= TransportBle && transport <= TransportNet && mask&(1<<transport) != 0
}

type Endpoint = model.Endpoint
type ALLBlueDevice ffi.Device
type Device = ALLBlueDevice
type BleDetail = model.BleDetail
type ClassicDetail = model.ClassicDetail
type UsbDetail = model.UsbDetail
type UsbInterfaceDescriptor = model.UsbInterfaceDescriptor
type SerialDetail = model.SerialDetail

func (d ALLBlueDevice) ToEndpoint() (Endpoint, error) {
	switch d.Transport {
	case TransportBle:
		if d.ID != "" {
			return ble.Endpoint{DeviceID: d.ID}, nil
		}
	case TransportClassic:
		if d.ID != "" {
			return classic.Endpoint{DeviceID: d.ID}, nil
		}
	case TransportUsb:
		if u := d.Usb; u != nil {
			return usb.Endpoint{DeviceID: d.ID, VID: u.VID, PID: u.PID, InterfaceNumber: u.InterfaceNumber, SerialNumber: u.SerialNumber}, nil
		}
	case TransportNet:
		if n := d.Net; n != nil {
			switch n.Protocol {
			case model.TCP:
				return model.TcpEndpoint{Host: n.Host, Port: n.Port, Bind: n.Bind}, nil
			case model.UDP:
				return model.UdpEndpoint{RemoteHost: n.Host, RemotePort: n.Port, Bind: n.Bind}, nil
			}
		}
	case TransportSerial:
		if s := d.Serial; s != nil && s.Path != "" {
			return serial.Endpoint{Path: s.Path}, nil
		}
	}
	return nil, ErrInvalidArg
}

func Devices(t Transport, filter func(ALLBlueDevice) bool) ([]ALLBlueDevice, error) {
	devices, err := ffi.Devices(t)
	if err != nil {
		return nil, err
	}
	out := make([]ALLBlueDevice, 0, len(devices))
	for _, raw := range devices {
		d := ALLBlueDevice(raw)
		if filter == nil || filter(d) {
			out = append(out, d)
		}
	}
	return out, nil
}

// DiscoverOptions permits the host to request access for a user-initiated scan.
type DiscoverOptions struct {
	Interactive bool
}

func Discover(ctx context.Context, t Transport, filter func(ALLBlueDevice) bool) (<-chan ALLBlueDevice, error) {
	return DiscoverWithOptions(ctx, t, filter, DiscoverOptions{})
}

func DiscoverWithOptions(ctx context.Context, t Transport, filter func(ALLBlueDevice) bool, options DiscoverOptions) (<-chan ALLBlueDevice, error) {
	return lifetime.Discover(ctx, filter, func(emit func(ALLBlueDevice)) (func(), error) {
		onDevice := func(d ffi.Device) { emit(ALLBlueDevice(d)) }
		if !options.Interactive {
			return ffi.Discover(t, false, onDevice)
		}
		type registration struct {
			stop func()
			err  error
		}
		registered := make(chan registration)
		go func() {
			if ctx.Err() != nil {
				return
			}
			stop, err := ffi.Discover(t, true, onDevice)
			select {
			case registered <- registration{stop, err}:
			case <-ctx.Done():
				if stop != nil {
					stop()
				}
			}
		}()
		select {
		case result := <-registered:
			if err := ctx.Err(); err != nil {
				if result.stop != nil {
					result.stop()
				}
				return nil, model.ContextError(err)
			}
			return result.stop, result.err
		case <-ctx.Done():
			return nil, model.ContextError(ctx.Err())
		}
	})
}

// ClassicDiscoveryOptions selects the initial cache for an explicit inquiry.
type ClassicDiscoveryOptions struct{ IncludeCached bool }

func DiscoverClassic(ctx context.Context, options ClassicDiscoveryOptions, filter func(ALLBlueDevice) bool) (<-chan ALLBlueDevice, error) {
	return lifetime.DiscoverUntil(ctx, filter, func(emit func(ALLBlueDevice), complete func()) (func(), error) {
		return ffi.DiscoverClassic(options.IncludeCached, func(d ffi.Device) { emit(ALLBlueDevice(d)) }, complete)
	})
}
