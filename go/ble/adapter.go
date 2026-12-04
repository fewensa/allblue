package ble

import (
	"context"
	"github.com/fewensa/allblue/go/internal/ffi"
)

// GetAdapterState reads the passive native observation.
func GetAdapterState(ctx context.Context) (AdapterState, error) { return ffi.AdapterState(ctx) }

// WatchAdapterState emits the current state and distinct changes until cancellation.
func WatchAdapterState(ctx context.Context) (<-chan AdapterState, error) {
	return ffi.WatchAdapterState(ctx)
}
