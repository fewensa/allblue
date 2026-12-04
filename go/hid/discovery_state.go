package hid

import (
	"context"

	native "github.com/fewensa/allblue/go/internal/ffi/hid"
	"github.com/fewensa/allblue/go/internal/lifetime"
	"github.com/fewensa/allblue/go/internal/model"
)

// IsDiscovering reports standalone HID arrival-monitor activity.
func IsDiscovering() (bool, error) { return native.IsDiscovering() }

// WatchDiscoveryState sends the current activity followed by changes. Cancel ctx to stop.
func WatchDiscoveryState(ctx context.Context) (<-chan bool, error) {
	if err := model.ContextError(ctx.Err()); err != nil {
		return nil, err
	}
	watch, err := native.WatchDiscoveryState()
	if err != nil {
		return nil, err
	}
	return lifetime.DiscoveryStates(ctx, watch), nil
}
