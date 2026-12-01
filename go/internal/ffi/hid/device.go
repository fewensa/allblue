// Package hid binds the standalone native HID library.
package hid

/*
#cgo CFLAGS: -I${SRCDIR}/../include
#cgo linux,amd64 LDFLAGS: -L${SRCDIR}/../lib/linux_amd64
#cgo linux,arm64 LDFLAGS: -L${SRCDIR}/../lib/linux_arm64
#cgo linux,arm LDFLAGS: -L${SRCDIR}/../lib/linux_arm
#cgo darwin,amd64 LDFLAGS: -L${SRCDIR}/../lib/darwin_amd64
#cgo darwin,arm64 LDFLAGS: -L${SRCDIR}/../lib/darwin_arm64
#cgo windows,amd64 LDFLAGS: -L${SRCDIR}/../lib/windows_amd64
#cgo windows,386 LDFLAGS: -L${SRCDIR}/../lib/windows_386
#cgo windows,arm64 LDFLAGS: -L${SRCDIR}/../lib/windows_arm64
#cgo LDFLAGS: -lallblue_hid
#cgo darwin LDFLAGS: -framework CoreFoundation -framework IOKit
#include "bridge.h"
*/
import "C"
import (
	"runtime"
	"runtime/cgo"
	"strings"
	"unsafe"

	"github.com/fewensa/allblue/go/internal/model"
)

type Device struct{ p *C.allblue_hid_device_t }
type Report struct {
	ReportID byte
	Payload  []byte
}
type Info struct {
	ID, Path, SerialNumber, Manufacturer, Product              string
	VID, PID, ReleaseNumber, UsagePage, Usage                  uint16
	BusType                                                    int32
	MaxInputReportLen, MaxOutputReportLen, MaxFeatureReportLen int
}

func call(fn func() C.int32_t) error {
	runtime.LockOSThread()
	defer runtime.UnlockOSThread()
	if code := fn(); code != 0 {
		return &model.Error{Code: int32(code), Message: C.GoString(C.allblue_hid_last_error_message())}
	}
	return nil
}

func info(p *C.allblue_hid_info_t) Info {
	return Info{
		ID:                  C.GoString(p.id),
		Path:                C.GoString(p.path),
		Manufacturer:        C.GoString(p.manufacturer),
		Product:             C.GoString(p.product),
		SerialNumber:        C.GoString(p.serial_number),
		VID:                 uint16(p.vid),
		PID:                 uint16(p.pid),
		ReleaseNumber:       uint16(p.release_number),
		UsagePage:           uint16(p.usage_page),
		Usage:               uint16(p.usage),
		BusType:             int32(p.bus_type),
		MaxInputReportLen:   int(p.max_input_report_len),
		MaxOutputReportLen:  int(p.max_output_report_len),
		MaxFeatureReportLen: int(p.max_feature_report_len),
	}
}

func Devices() ([]Info, error) {
	var list *C.allblue_hid_info_t
	var count C.size_t
	if err := call(func() C.int32_t { return C.allblue_hid_devices(nil, nil, &list, &count) }); err != nil {
		return nil, err
	}
	defer C.allblue_hid_devices_free(list, count)
	out := make([]Info, int(count))
	items := unsafe.Slice(list, int(count))
	for i := range items {
		out[i] = info(&items[i])
	}
	return out, nil
}

func Discover(fn func(Info)) (func(), error) {
	h := cgo.NewHandle(fn)
	var p *C.allblue_hid_discoverer_t
	if err := call(func() C.int32_t { return C.discover(C.uintptr_t(h), &p) }); err != nil {
		h.Delete()
		return nil, err
	}
	return func() { C.allblue_hid_discover_stop(p); h.Delete() }, nil
}

func Open(id string) (*Device, error) {
	if id == "" || strings.ContainsRune(id, 0) {
		return nil, model.ErrInvalidArg
	}
	value := C.CString(id)
	defer C.free(unsafe.Pointer(value))
	var p *C.allblue_hid_device_t
	if err := call(func() C.int32_t { return C.allblue_hid_open(value, &p) }); err != nil {
		return nil, err
	}
	return &Device{p}, nil
}

func ptr(p []byte) *C.uint8_t { return (*C.uint8_t)(unsafe.Pointer(unsafe.SliceData(p))) }
func (d *Device) Write(id byte, p []byte) (int, error) {
	var n C.size_t
	err := call(func() C.int32_t {
		return C.allblue_hid_write_output_report(d.p, C.uint8_t(id), ptr(p), C.size_t(len(p)), &n)
	})
	return int(n), err
}

func (d *Device) Read(p []byte, ms int64) (byte, int, error) {
	var id C.uint8_t
	var n C.size_t
	err := call(func() C.int32_t {
		return C.allblue_hid_read_input_report(d.p, &id, ptr(p), C.size_t(len(p)), C.int64_t(ms), &n)
	})
	return byte(id), int(n), err
}

func (d *Device) Clear() error {
	return call(func() C.int32_t { return C.allblue_hid_clear_read_buffer(d.p) })
}

func (d *Device) Send(id byte, p []byte) error {
	return call(func() C.int32_t {
		return C.allblue_hid_send_feature_report(d.p, C.uint8_t(id), ptr(p), C.size_t(len(p)))
	})
}

func (d *Device) Get(id byte, p []byte) (int, error) {
	var n C.size_t
	err := call(func() C.int32_t {
		return C.allblue_hid_get_feature_report(d.p, C.uint8_t(id), ptr(p), C.size_t(len(p)), &n)
	})
	return int(n), err
}

func (d *Device) Watch(fn func(Report)) (func(), error) {
	h := cgo.NewHandle(fn)
	var id C.uint64_t
	if err := call(func() C.int32_t { return C.watch(d.p, C.uintptr_t(h), &id) }); err != nil {
		h.Delete()
		return nil, err
	}
	return func() { C.allblue_hid_unwatch(d.p, id); h.Delete() }, nil
}

func (d *Device) Close() error { return call(func() C.int32_t { return C.allblue_hid_close(d.p) }) }
func (d *Device) Free()        { C.allblue_hid_free(d.p) }
