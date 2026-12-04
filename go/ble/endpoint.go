// Package ble configures Bluetooth Low Energy connections.
package ble

import "github.com/fewensa/allblue/go/internal/model"

type Profile = model.BleProfile
type WriteWithResponse = model.BleWriteWithResponse
type BleServiceSelectionOrder = model.BleServiceSelectionOrder
type Endpoint = model.BleEndpoint
type UUIDMatch = model.BleUUIDMatch
type ProfileCandidate = model.BleProfileCandidate
type ManufacturerRecord = model.BleManufacturerRecord
type MTU = model.BleMTU
type ProfileInfo = model.BleProfileInfo
type AdapterState = model.BleAdapterState

const (
	ProfileAuto          = model.ProfileAuto
	ProfileIvtFF00       = model.ProfileIvtFF00
	ProfileFscUART       = model.ProfileFscUART
	ProfileCustom        = model.ProfileCustom
	WriteAuto            = model.WriteAuto
	WriteWithoutResponse = model.WriteWithoutResponse
	WriteResponse        = model.WriteResponse
	Auto                 = model.Auto
	DeclarationOrder     = model.DeclarationOrder
)
const (
	StateUnknown AdapterState = iota
	StateOn
	StateOff
	StateUnauthorized
	StateUnsupported
)

func Exact(uuid string) UUIDMatch      { return UUIDMatch{Kind: 0, Value: uuid} }
func Prefix(prefix string) UUIDMatch   { return UUIDMatch{Kind: 1, Value: prefix} }
func Pattern(pattern string) UUIDMatch { return UUIDMatch{Kind: 2, Value: pattern} }
