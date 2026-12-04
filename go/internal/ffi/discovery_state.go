package ffi

/*
#include <allblue/allblue.h>
*/
import "C"

import "github.com/fewensa/allblue/go/internal/model"

func IsDiscovering(t model.Transport) (bool, error) {
	var out C.uint8_t
	err := call(func() C.allblue_status_t { return C.allblue_is_discovering(C.int32_t(t), &out) })
	return out != 0, err
}

type DiscoveryStateWatcher struct {
	ptr *C.allblue_discovery_state_watcher_t
}

func WatchDiscoveryState(t model.Transport) (*DiscoveryStateWatcher, error) {
	var ptr *C.allblue_discovery_state_watcher_t
	if err := call(func() C.allblue_status_t { return C.allblue_watch_discovery_state(C.int32_t(t), &ptr) }); err != nil {
		return nil, err
	}
	return &DiscoveryStateWatcher{ptr}, nil
}

func (w *DiscoveryStateWatcher) Next() (state bool, ok bool) {
	var out C.int32_t
	status := C.allblue_discovery_state_next(w.ptr, 1, &out)
	return out == 1, status == 0 && out >= 0
}

func (w *DiscoveryStateWatcher) Stop() { C.allblue_discovery_state_stop(w.ptr) }
func (w *DiscoveryStateWatcher) Free() { C.allblue_discovery_state_free(w.ptr) }
