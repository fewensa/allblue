package ffi

/*
#include "net_bridge.h"
*/
import "C"

import (
	"context"
	"runtime"
	"sync"

	"github.com/fewensa/allblue/go/internal/model"
)

// ProcessNetworkLease retains the process route until Close succeeds.
type ProcessNetworkLease struct{ state *processRoute }

type processRoute struct {
	mu  sync.Mutex
	ptr *C.allblue_process_network_lease_t
}

func (lease *ProcessNetworkLease) Close() error {
	if lease == nil || lease.state == nil {
		return nil
	}
	return lease.state.close()
}

func (lease *processRoute) close() error {
	lease.mu.Lock()
	defer lease.mu.Unlock()
	if lease.ptr == nil {
		return nil
	}
	if err := call(func() C.allblue_status_t { return C.allblue_process_network_release(lease.ptr) }); err != nil {
		return err
	}
	lease.ptr = nil
	runtime.SetFinalizer(lease, nil)
	return nil
}

func (lease *processRoute) free() {
	C.allblue_process_network_free(lease.ptr)
}

func AcquireProcessNetwork(ctx context.Context, selected *model.NetworkBinding, wifi *model.WifiHotspotConfig, interactive bool) (*ProcessNetworkLease, error) {
	if (selected == nil) == (wifi == nil) {
		return nil, model.ErrInvalidArg
	}
	if err := model.ContextError(ctx.Err()); err != nil {
		return nil, err
	}
	var out *C.allblue_process_network_lease_t
	var a netArgs
	defer a.free()
	var err error
	if wifi != nil {
		err = withWifiConfig(ctx, *wifi, func(config *C.allblue_wifi_config_t) error {
			return call(func() C.allblue_status_t {
				return C.allblue_process_network_acquire_wifi(config, flag(interactive), &out)
			})
		})
	} else {
		binding := a.binding(*selected)
		if binding == nil {
			binding = &C.allblue_network_binding_t{}
		}
		if a.err != nil {
			return nil, a.err
		}
		err = call(func() C.allblue_status_t { return C.allblue_process_network_acquire(binding, &out) })
	}
	if cancelled := model.ContextError(ctx.Err()); cancelled != nil {
		C.allblue_process_network_free(out)
		return nil, cancelled
	}
	if err != nil {
		return nil, err
	}
	state := &processRoute{ptr: out}
	runtime.SetFinalizer(state, (*processRoute).free)
	return &ProcessNetworkLease{state}, nil
}
