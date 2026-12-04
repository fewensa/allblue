package model

import "time"

type BleProfile int32

const (
	ProfileAuto BleProfile = iota
	ProfileIvtFF00
	ProfileFscUART
	ProfileCustom BleProfile = 1000
)

type BleWriteWithResponse int32

const (
	WriteAuto BleWriteWithResponse = iota
	WriteWithoutResponse
	WriteResponse
)

type BleServiceSelectionOrder uint

const (
	Auto BleServiceSelectionOrder = iota
	DeclarationOrder
)

type BleUUIDMatch struct {
	Kind  int32
	Value string
}
type BleProfileCandidate struct{ Service, Write, Notify, Flow BleUUIDMatch }
type BleManufacturerRecord struct {
	CompanyID uint16
	Data      []byte
}
type BleAdapterState int32
type BleMTU struct {
	ATTMTU, MaxWritePayload, PeerLimit *uint32
	EffectivePayload                   uint32
}
type BleProfileInfo struct {
	ServiceUUID, WriteUUID, NotifyUUID, FlowUUID string
	WriteWithResponse                            bool
	WriteMode                                    WriteMode
}

type BleEndpoint struct {
	PreferredMTU                                           uint16
	WriteStallTimeout, InterChunkDelay                     time.Duration
	IVTFallbackOnCreditTimeout                             bool
	ProfileCandidates                                      []BleProfileCandidate
	ServiceSelectionOrder                                  BleServiceSelectionOrder
	DeviceID, ServiceUUID, WriteUUID, NotifyUUID, FlowUUID string
	Profile                                                BleProfile
	WriteWithResponse                                      BleWriteWithResponse
	WriteMode                                              WriteMode
	OverrideChunkSize, RingCapacity                        uint
	CustomFlow                                             *CustomFlowConfig
}

func (BleEndpoint) EndpointKind() Transport { return Ble }
