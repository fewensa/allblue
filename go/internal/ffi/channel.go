// Package ffi binds the channel ABI. Callers hold a lifetime reference during each operation.
package ffi

/*
#cgo CFLAGS: -I${SRCDIR}/include
#cgo linux,!android,amd64 LDFLAGS: -L${SRCDIR}/lib/linux_amd64
#cgo linux,!android,arm64 LDFLAGS: -L${SRCDIR}/lib/linux_arm64
#cgo linux,!android,arm LDFLAGS: -L${SRCDIR}/lib/linux_arm
#cgo darwin,!ios LDFLAGS: -framework CoreWLAN
#cgo ios LDFLAGS: -framework NetworkExtension -framework SystemConfiguration
#cgo windows LDFLAGS: -lws2_32 -liphlpapi -lwlanapi
#cgo darwin,amd64 LDFLAGS: -L${SRCDIR}/lib/darwin_amd64
#cgo darwin,arm64 LDFLAGS: -L${SRCDIR}/lib/darwin_arm64
#cgo windows,amd64 LDFLAGS: -L${SRCDIR}/lib/windows_amd64
#cgo windows,386 LDFLAGS: -L${SRCDIR}/lib/windows_386
#cgo windows,arm64 LDFLAGS: -L${SRCDIR}/lib/windows_arm64
#cgo LDFLAGS: -lallblue
#cgo linux,!android LDFLAGS: -ldbus-1
#cgo darwin LDFLAGS: -lobjc -framework Foundation -framework CoreFoundation -framework CoreBluetooth -framework IOBluetooth -framework IOKit -framework ExternalAccessory
#include "bridge.h"
*/
import "C"
import (
	"runtime"
	"runtime/cgo"
	"sync"
	"unsafe"

	"github.com/fewensa/allblue/go/internal/model"
)

type Channel struct {
	ptr    *C.allblue_channel_t
	flowMu sync.Mutex
	flow   cgo.Handle
}

func call(fn func() C.allblue_status_t) error {
	runtime.LockOSThread()
	defer runtime.UnlockOSThread()
	if code := fn(); code != 0 {
		return &model.Error{Code: int32(code), Message: C.GoString(C.allblue_last_error_message())}
	}
	return nil
}

func bytesPtr(p []byte) *C.uint8_t { return (*C.uint8_t)(unsafe.Pointer(unsafe.SliceData(p))) }
func (c *Channel) WriteCharacteristic(p []byte, uuid string, withResponse *bool, mode model.WriteMode) error {
	var a stringsArg
	defer a.free()
	id := a.get(uuid)
	if a.err != nil {
		return a.err
	}
	response := C.int32_t(-1)
	if withResponse != nil {
		response = C.int32_t(flag(*withResponse))
	}
	return call(func() C.allblue_status_t {
		return C.allblue_ble_write_characteristic(c.ptr, id, response, C.int32_t(mode), bytesPtr(p), C.size_t(len(p)))
	})
}

func (c *Channel) Write(p []byte, mode model.WriteMode) error {
	return call(func() C.allblue_status_t {
		return C.allblue_channel_write(c.ptr, bytesPtr(p), C.size_t(len(p)), C.int32_t(mode))
	})
}

func (c *Channel) Read(p []byte, ms uint32, try bool) (int, error) {
	var n C.size_t
	err := call(func() C.allblue_status_t {
		if try {
			return C.allblue_channel_try_read(c.ptr, bytesPtr(p), C.size_t(len(p)), &n)
		}
		return C.allblue_channel_read(c.ptr, bytesPtr(p), C.size_t(len(p)), C.uint32_t(ms), &n)
	})
	return int(n), err
}

func (c *Channel) Clear() error {
	return call(func() C.allblue_status_t { return C.allblue_channel_clear_read_buffer(c.ptr) })
}

func (c *Channel) State() model.ConnectionState {
	return model.ConnectionState(C.allblue_channel_state(c.ptr))
}

func (c *Channel) MaxPacketSize() int { return int(C.allblue_channel_max_packet_size(c.ptr)) }
func (c *Channel) Close() error {
	return call(func() C.allblue_status_t { return C.allblue_channel_close(c.ptr) })
}

func (c *Channel) Free() {
	C.allblue_channel_free(c.ptr)
	if c.flow != 0 {
		c.flow.Delete()
	}
}

func (c *Channel) SetFlow(config model.CustomFlowConfig) error {
	if config.ParsePacket == nil && (config.InitialCredits != 0 || config.InitialMTU != 0) {
		return model.ErrInvalidArg
	}
	c.flowMu.Lock()
	defer c.flowMu.Unlock()
	var h cgo.Handle
	var flow *C.allblue_custom_flow_t
	if config.ParsePacket != nil {
		h = cgo.NewHandle(config.ParsePacket)
		value := C.flow_config(C.uint32_t(config.InitialCredits), C.uint32_t(config.InitialMTU), C.uintptr_t(h))
		flow = &value
	}
	err := call(func() C.allblue_status_t { return C.allblue_channel_set_custom_flow(c.ptr, flow) })
	if err != nil {
		if h != 0 {
			h.Delete()
		}
		return err
	}
	if c.flow != 0 {
		c.flow.Delete()
	}
	c.flow = h
	return nil
}

func (c *Channel) watch(h cgo.Handle, register func(*C.uint64_t) C.allblue_status_t) (func(), error) {
	var id C.uint64_t
	if err := call(func() C.allblue_status_t { return register(&id) }); err != nil {
		h.Delete()
		return nil, err
	}
	return func() { C.allblue_channel_unwatch(c.ptr, id); h.Delete() }, nil
}

func (c *Channel) Watch(fn func([]byte)) (func(), error) {
	h := cgo.NewHandle(fn)
	return c.watch(h, func(id *C.uint64_t) C.allblue_status_t { return C.watch_data(c.ptr, C.uintptr_t(h), id) })
}

func (c *Channel) WatchPackets(fn func(model.Packet)) (func(), error) {
	h := cgo.NewHandle(fn)
	return c.watch(h, func(id *C.uint64_t) C.allblue_status_t { return C.watch_packets(c.ptr, C.uintptr_t(h), id) })
}

func (c *Channel) WatchState(fn func(model.ConnectionState)) (func(), error) {
	h := cgo.NewHandle(fn)
	return c.watch(h, func(id *C.uint64_t) C.allblue_status_t { return C.watch_state(c.ptr, C.uintptr_t(h), id) })
}
