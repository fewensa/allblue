package ffi

/*
#include "bridge.h"
*/
import "C"

import (
	"unsafe"

	"github.com/fewensa/allblue/go/internal/model"
)

func ShowAccessoryPicker(timeout uint32) error {
	return call(func() C.allblue_status_t {
		return C.allblue_classic_show_accessory_picker(C.uint32_t(timeout))
	})
}

type AccessoryWatcher struct {
	ptr *C.struct_allblue_accessory_watcher
}

func WatchAccessories() (*AccessoryWatcher, error) {
	var ptr *C.struct_allblue_accessory_watcher
	if err := call(func() C.allblue_status_t { return C.allblue_classic_watch_accessories(&ptr) }); err != nil {
		return nil, err
	}
	return &AccessoryWatcher{ptr}, nil
}

func (w *AccessoryWatcher) Next() (model.AccessoryEvent, bool, error) {
	var attached C.uint8_t
	var raw *C.allblue_device_t
	if err := call(func() C.allblue_status_t {
		return C.allblue_classic_accessory_next(w.ptr, 1, &attached, &raw)
	}); err != nil || raw == nil {
		return model.AccessoryEvent{}, false, err
	}
	defer C.allblue_devices_free(raw, 1)
	dev := model.AccessoryDevice{ID: C.GoString(raw.id), Name: C.GoString(raw.name)}
	for _, protocol := range unsafe.Slice(raw.service_uuids, int(raw.service_uuids_len)) {
		dev.MFiProtocols = append(dev.MFiProtocols, C.GoString(protocol))
	}
	return model.AccessoryEvent{Attached: attached != 0, Device: dev}, true, nil
}

func (w *AccessoryWatcher) Stop() { C.allblue_classic_accessory_stop(w.ptr) }
func (w *AccessoryWatcher) Free() { C.allblue_classic_accessory_free(w.ptr) }
