package hid

/*
#include <allblue/allblue_hid.h>
*/
import "C"
import (
	"bytes"
	"runtime/cgo"
	"unsafe"
)

//export goHidReport
func goHidReport(id C.uint8_t, p *C.uint8_t, n C.size_t, h C.uintptr_t) {
	cgo.Handle(h).Value().(func(Report))(Report{byte(id), bytes.Clone(unsafe.Slice((*byte)(p), int(n)))})
}

//export goHidDiscoveryReady
func goHidDiscoveryReady(h C.uintptr_t) {
	ready := cgo.Handle(h).Value().(chan struct{})
	select {
	case ready <- struct{}{}:
	default:
	}
}
