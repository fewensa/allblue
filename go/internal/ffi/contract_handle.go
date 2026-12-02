//go:build sdkcontract

package ffi

/*
#include "bridge.h"
*/
import "C"
import "unsafe"

func FromContractHandle(handle unsafe.Pointer) *Channel {
	return &Channel{ptr: (*C.allblue_channel_t)(handle)}
}
