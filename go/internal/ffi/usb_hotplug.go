package ffi

/*
#include "bridge.h"
*/
import "C"
import "sync"

type UsbHotplug struct {
	mu  sync.Mutex
	ptr *C.allblue_usb_hotplug_t
}

func WatchUsbHotplug() (*UsbHotplug, error) {
	var p *C.allblue_usb_hotplug_t
	if err := call(func() C.allblue_status_t { return C.allblue_usb_watch_hotplug(&p) }); err != nil {
		return nil, err
	}
	return &UsbHotplug{ptr: p}, nil
}

func (w *UsbHotplug) Next(timeout uint32) (int, Device, error) {
	w.mu.Lock()
	defer w.mu.Unlock()
	var row *C.allblue_device_t
	var kind C.int32_t
	err := call(func() C.allblue_status_t { return C.allblue_usb_hotplug_next(w.ptr, C.uint32_t(timeout), &kind, &row) })
	if err != nil || row == nil {
		return 0, Device{}, err
	}
	defer C.allblue_devices_free(row, 1)
	return int(kind), device(row), nil
}

func (w *UsbHotplug) Close() {
	w.mu.Lock()
	defer w.mu.Unlock()
	C.allblue_usb_hotplug_close(w.ptr)
	w.ptr = nil
}
