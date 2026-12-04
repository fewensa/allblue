package hid

/*
#include "bridge.h"
*/
import "C"

import "runtime/cgo"

type ArrivalQueue struct {
	raw      *C.allblue_hid_discover_watcher_t
	callback cgo.Handle
	Ready    <-chan struct{}
}

func Discover() (*ArrivalQueue, error) {
	ready := make(chan struct{}, 1)
	h := cgo.NewHandle(ready)
	var raw *C.allblue_hid_discover_watcher_t
	if err := call(func() C.int32_t { return C.discover(C.uintptr_t(h), &raw) }); err != nil {
		h.Delete()
		return nil, err
	}
	return &ArrivalQueue{raw, h, ready}, nil
}

func (q *ArrivalQueue) Next() (*Info, error) {
	var p *C.allblue_hid_info_t
	if err := call(func() C.int32_t { return C.allblue_hid_discover_watcher_try_next(q.raw, &p) }); err != nil || p == nil {
		return nil, err
	}
	defer C.allblue_hid_devices_free(p, 1)
	value := info(p)
	return &value, nil
}

func (q *ArrivalQueue) Close() {
	C.allblue_hid_discover_watcher_close(q.raw)
	q.callback.Delete()
}
