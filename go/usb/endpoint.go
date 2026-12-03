// Package usb configures USB connections.
package usb

import "github.com/fewensa/allblue/go/internal/model"

type Backend int32

const (
	BackendAuto Backend = iota
	BackendUsbPrint
	BackendWinUSB
	BackendLibusb
)

type ZeroLengthInPolicy uint

const (
	Ignore ZeroLengthInPolicy = iota
	EmitEmptyPacket
	CloseStream
)

type Endpoint struct {
	ZeroLengthInPolicy ZeroLengthInPolicy
	VID, PID           uint16
	SerialNumber       string
	Backend            Backend
	// A negative interface selects automatic discovery. Zero endpoints select automatic discovery.
	InterfaceNumber, InEndpoint, OutEndpoint int32
	AndroidFD                                *int32
	RingCapacity                             uint
	DeviceID                                 string
	ConfigurationValue, AlternateSetting     *uint8
	DetachKernelDriver                       *bool
}

func (Endpoint) EndpointKind() model.Transport { return model.USB }
