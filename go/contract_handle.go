//go:build sdkcontract

package allblue

import (
	"unsafe"

	native "github.com/fewensa/allblue/go/internal/ffi"
)

// FromContractHandle takes ownership of a native handle opened by the contract peer.
func FromContractHandle(handle unsafe.Pointer) *Channel {
	return newChannel(native.FromContractHandle(handle))
}
