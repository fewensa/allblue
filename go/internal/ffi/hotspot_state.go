package ffi

/*
#include <allblue/allblue.h>
*/
import "C"

import (
	"context"
	"runtime"

	"github.com/fewensa/allblue/go/internal/model"
)

type WifiHotspotState int32

const (
	WifiHotspotConnected WifiHotspotState = C.ALLBLUE_WIFI_HOTSPOT_CONNECTED
	WifiHotspotUnknown   WifiHotspotState = C.ALLBLUE_WIFI_HOTSPOT_UNKNOWN
	WifiHotspotLost      WifiHotspotState = C.ALLBLUE_WIFI_HOTSPOT_LOST
)

// WatchState sends a fresh observation followed by changes. Cancel ctx to stop.
func (session *WifiHotspotSession) WatchState(ctx context.Context) (<-chan WifiHotspotState, error) {
	if err := model.ContextError(ctx.Err()); err != nil {
		return nil, err
	}
	states := make(chan WifiHotspotState)
	if session.owner == nil {
		close(states)
		return states, nil
	}
	defer runtime.KeepAlive(session.owner)
	s := session.owner.state
	var watch *C.allblue_wifi_state_watch_t
	s.mu.Lock()
	if s.raw == nil {
		s.mu.Unlock()
		close(states)
		return states, nil
	}
	err := call(func() C.allblue_status_t { return C.allblue_wifi_session_watch_state(s.raw, &watch) })
	if err != nil {
		s.mu.Unlock()
		return nil, err
	}
	s.watches.Add(1)
	s.mu.Unlock()
	go func() {
		defer s.watches.Done()
		defer close(states)
		defer C.allblue_wifi_state_free(watch)
		done := make(chan struct{})
		stop := context.AfterFunc(ctx, func() {
			C.allblue_wifi_state_cancel(watch)
			close(done)
		})
		defer func() {
			if !stop() {
				<-done
			}
		}()
		for ctx.Err() == nil {
			var state C.int32_t
			status := C.allblue_wifi_state_next(watch, ^C.uint32_t(0), &state)
			if status == C.ALLBLUE_ERR_TIMEOUT {
				continue
			}
			if status != C.ALLBLUE_OK || state < 0 {
				return
			}
			select {
			case states <- WifiHotspotState(state):
			case <-ctx.Done():
				return
			case <-s.done:
				return
			}
		}
	}()
	return states, nil
}
