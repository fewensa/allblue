package allblue

import (
	"context"

	"github.com/fewensa/allblue/go/internal/ffi"
	"github.com/fewensa/allblue/go/internal/model"
)

// IsDiscovering reports activity for t, or any transport for TransportAll.
func IsDiscovering(t Transport) (bool, error) { return ffi.IsDiscovering(t) }

// WatchDiscoveryState sends the current activity followed by changes. Cancel ctx to stop.
func WatchDiscoveryState(ctx context.Context, t Transport) (<-chan bool, error) {
	if err := model.ContextError(ctx.Err()); err != nil {
		return nil, err
	}
	watch, err := ffi.WatchDiscoveryState(t)
	if err != nil {
		return nil, err
	}
	states := make(chan bool)
	stopped := make(chan struct{})
	unregister := context.AfterFunc(ctx, func() {
		watch.Stop()
		close(stopped)
	})
	go func() {
		defer close(states)
		defer func() {
			if !unregister() {
				<-stopped
			}
			watch.Free()
		}()
		for ctx.Err() == nil {
			state, ok := watch.Next()
			if !ok {
				return
			}
			select {
			case states <- state:
			case <-ctx.Done():
				return
			}
		}
	}()
	return states, nil
}
