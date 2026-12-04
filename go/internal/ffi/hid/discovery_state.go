package hid

/*
#include <allblue/allblue_hid.h>
*/
import "C"

func IsDiscovering() (bool, error) {
	var out C.uint8_t
	err := call(func() C.int32_t { return C.allblue_hid_is_discovering(&out) })
	return out != 0, err
}

type DiscoveryStateWatcher struct {
	ptr *C.allblue_hid_discovery_state_watcher_t
}

func WatchDiscoveryState() (*DiscoveryStateWatcher, error) {
	var ptr *C.allblue_hid_discovery_state_watcher_t
	if err := call(func() C.int32_t { return C.allblue_hid_watch_discovery_state(&ptr) }); err != nil {
		return nil, err
	}
	return &DiscoveryStateWatcher{ptr}, nil
}

func (w *DiscoveryStateWatcher) Next() (state bool, ok bool) {
	var out C.int32_t
	status := C.allblue_hid_discovery_state_next(w.ptr, 1, &out)
	return out == 1, status == 0 && out >= 0
}

func (w *DiscoveryStateWatcher) Stop() { C.allblue_hid_discovery_state_stop(w.ptr) }
func (w *DiscoveryStateWatcher) Free() { C.allblue_hid_discovery_state_free(w.ptr) }
