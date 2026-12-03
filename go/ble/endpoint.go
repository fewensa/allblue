// Package ble configures Bluetooth Low Energy connections.
package ble

import "github.com/fewensa/allblue/go/internal/model"

type Profile int32

const (
	ProfileAuto Profile = iota
	ProfileIvtFF00
	ProfileFscUART
	ProfileCustom Profile = 1000
)

type WriteWithResponse int32

const (
	WriteAuto WriteWithResponse = iota
	WriteWithoutResponse
	WriteResponse
)

type BleServiceSelectionOrder uint

const (
	Auto BleServiceSelectionOrder = iota
	DeclarationOrder
)

type Endpoint struct {
	ServiceSelectionOrder                                  BleServiceSelectionOrder
	DeviceID, ServiceUUID, WriteUUID, NotifyUUID, FlowUUID string
	Profile                                                Profile
	WriteWithResponse                                      WriteWithResponse
	WriteMode                                              model.WriteMode
	OverrideChunkSize, RingCapacity                        uint
	CustomFlow                                             *model.CustomFlowConfig
}

func (Endpoint) EndpointKind() model.Transport { return model.Ble }
