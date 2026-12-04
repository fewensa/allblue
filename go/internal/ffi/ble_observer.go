package ffi

/*
#include <allblue/allblue.h>
*/
import "C"
import (
	"context"
	"github.com/fewensa/allblue/go/internal/model"
	"math"
)

func AdapterState(ctx context.Context) (model.BleAdapterState, error) {
	if err := model.ContextError(ctx.Err()); err != nil {
		return 0, err
	}
	var v C.int32_t
	err := call(func() C.allblue_status_t { return C.allblue_ble_adapter_state(&v) })
	return model.BleAdapterState(v), err
}
func observe[T any](ctx context.Context, closed <-chan struct{}, ptr *C.allblue_ble_observer_t, next func() (T, C.allblue_status_t)) <-chan T {
	out := make(chan T)
	stopped := make(chan struct{})
	unregister := context.AfterFunc(ctx, func() {
		C.allblue_ble_observer_cancel(ptr)
		close(stopped)
	})
	go func() {
		defer close(out)
		defer func() {
			if !unregister() {
				<-stopped
			}
			C.allblue_ble_observer_free(ptr)
		}()
		for ctx.Err() == nil {
			v, status := next()
			if status == C.ALLBLUE_ERR_TIMEOUT {
				continue
			}
			if status != 0 {
				return
			}
			select {
			case out <- v:
			case <-ctx.Done():
				return
			case <-closed:
				return
			}
		}
	}()
	return out
}
func WatchAdapterState(ctx context.Context) (<-chan model.BleAdapterState, error) {
	if err := model.ContextError(ctx.Err()); err != nil {
		return nil, err
	}
	var ptr *C.allblue_ble_observer_t
	if err := call(func() C.allblue_status_t { return C.allblue_ble_watch_adapter_state(&ptr) }); err != nil {
		return nil, err
	}
	return observe(ctx, nil, ptr, func() (model.BleAdapterState, C.allblue_status_t) {
		var v C.int32_t
		status := C.allblue_ble_adapter_state_next(ptr, math.MaxUint32, &v)
		return model.BleAdapterState(v), status
	}), nil
}
func (c *Channel) WatchMTU(ctx context.Context, closed <-chan struct{}) (<-chan model.BleMTU, error) {
	if err := model.ContextError(ctx.Err()); err != nil {
		return nil, err
	}
	var ptr *C.allblue_ble_observer_t
	if err := call(func() C.allblue_status_t { return C.allblue_ble_watch_mtu(c.ptr, &ptr) }); err != nil {
		return nil, err
	}
	return observe(ctx, closed, ptr, func() (model.BleMTU, C.allblue_status_t) {
		var v C.allblue_ble_mtu_t
		status := C.allblue_ble_mtu_next(ptr, math.MaxUint32, &v)
		return decodeMTU(v), status
	}), nil
}
