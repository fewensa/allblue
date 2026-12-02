//go:build sdkcontract

package hid

/*
#include "bridge.h"
*/
import "C"
import "unsafe"

func FromContractHandle(handle unsafe.Pointer) *Device {
	return &Device{p: (*C.allblue_hid_device_t)(handle)}
}
