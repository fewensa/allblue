package model

type ClassicOptions struct {
	OverflowPolicy                 OverflowPolicy
	DeviceID, SPPUUID, MFiProtocol string
	// RFCOMMChannel selects a direct server channel from 1 to 30. Zero uses SDP.
	RFCOMMChannel      uint8
	Secure             bool
	ReadBufferCapacity uint
	RingCapacity       uint
}

func (ClassicOptions) EndpointKind() Transport { return Classic }

type AccessoryDevice struct {
	ID, Name     string
	MFiProtocols []string
}

type AccessoryEvent struct {
	Attached bool
	Device   AccessoryDevice
}
