package allblue

import (
	"context"

	"github.com/fewensa/allblue/go/internal/ffi"
	"github.com/fewensa/allblue/go/internal/lifetime"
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
	return lifetime.DiscoveryStates(ctx, watch), nil
}
