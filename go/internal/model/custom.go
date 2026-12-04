package model

import "time"

type DriverOwnership int32

const (
	DriverBorrowed DriverOwnership = iota
	DriverTransferred
)

type DriverFraming int32

const (
	DriverStream DriverFraming = iota
	DriverDatagram
)

// DriverSink accepts inbound events for one attachment.
type DriverSink interface {
	Push([]byte)
	PushFlowControl([]byte)
	NotifyWriteReady()
	Disconnect(DisconnectKind) error
}

// DriverWriteControl belongs to one WritePacket call.
type DriverWriteControl interface {
	Cancelled() bool
	Submitted()
}

type DriverWriteResult struct {
	ConfirmedBytes  int
	DeliveryUnknown bool
}

// CustomDriver supplies callbacks for an externally managed connection.
// Implementations must allow inbound callbacks and writes to run concurrently.
type CustomDriver interface {
	Attach(DriverSink) error
	Detach(DriverSink)
	MaxPacketSize() int
	WriteReady() bool
	WritePacket([]byte, DriverWriteControl) (DriverWriteResult, error)
}

// CustomGatt is the optional BLE capability implemented by a CustomDriver.
type CustomGatt interface {
	ProfileInfo() (BleProfileInfo, error)
	ReadCharacteristic(characteristicUUID, serviceUUID string, timeout time.Duration) ([]byte, error)
	MTU(peerLimit *uint32) (BleMTU, error)
	ObservesMTU() bool
}

// CustomEndpoint borrows its Driver unless Ownership is DriverTransferred.
// Transfer requires io.Closer and starts when Attach is called.
type CustomEndpoint struct {
	Driver             CustomDriver
	Ownership          DriverOwnership
	Framing            DriverFraming
	Confirmation       WriteConfirmation
	ObservesSubmission bool
	ReadBufferCapacity uint
	WriteMode          WriteMode
}

func (CustomEndpoint) EndpointKind() Transport { return Custom }
