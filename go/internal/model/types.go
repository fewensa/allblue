// Package model holds value types shared by endpoint packages and the native bridge.
package model

type Transport int32

const (
	Ble Transport = iota + 1
	Classic
	USB
	Serial
	Net
	Custom
)

type Endpoint interface{ EndpointKind() Transport }
type WriteMode int32
type FlowDecision struct{ CreditDelta, NewMTU int32 }
type CustomFlowConfig struct {
	InitialCredits, InitialMTU uint32
	ParsePacket                func([]byte) FlowDecision
}
type ConnectionState int32

type PacketKind uint8

const (
	PacketData PacketKind = iota
	PacketFlowControl
)

type Packet struct {
	Kind               PacketKind
	RemoteIP, Source   string
	RemotePort         uint16
	Data               []byte
	ServiceUUID        string
	CharacteristicUUID string
}

const Disconnected ConnectionState = 3

type BleDetail struct {
	LocalName, Address    *string
	TxPowerDBm            *int16
	ServiceData           map[string][]byte
	ManufacturerRecords   []BleManufacturerRecord
	RSSI                  int16
	Connectable           bool
	ManufacturerCompanyID uint16
	ManufacturerData      []byte
	ServiceUUIDs          []string
}
type ClassicDetail struct{ Paired bool }
type UsbInterfaceDescriptor struct {
	Number, AlternateSetting, ClassCode, SubclassCode, ProtocolCode, EndpointCount uint8
}

type UsbDetail struct {
	DeviceName      string
	Interfaces      []UsbInterfaceDescriptor
	VID, PID        uint16
	InterfaceNumber int32
	SerialNumber    string
}
type SerialDetail struct{ Path string }
