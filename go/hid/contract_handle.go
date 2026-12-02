//go:build sdkcontract

package hid

import (
	"unsafe"

	native "github.com/fewensa/allblue/go/internal/ffi/hid"
)

// FromContractHandle takes ownership of a native handle opened by the contract peer.
func FromContractHandle(handle unsafe.Pointer) *Device {
	return newDevice(native.FromContractHandle(handle))
}
