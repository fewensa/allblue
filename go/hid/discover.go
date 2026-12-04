package hid

import (
	"context"

	native "github.com/fewensa/allblue/go/internal/ffi/hid"
)

// DiscoverWithErrors streams arrivals and reports a terminal provider failure on failures.
// Both channels close when the monitor stops. Cancel ctx to stop early.
func DiscoverWithErrors(ctx context.Context, filter func(Info) bool) (events <-chan Info, failures <-chan error, err error) {
	if err := ctx.Err(); err != nil {
		return nil, nil, err
	}
	queue, err := native.Discover()
	if err != nil {
		return nil, nil, err
	}
	arrivals := make(chan Info)
	terminal := make(chan error, 1)
	go func() {
		defer close(arrivals)
		defer close(terminal)
		defer queue.Close()
		for ctx.Err() == nil {
			info, err := queue.Next()
			if err != nil {
				if ctx.Err() == nil {
					terminal <- err
				}
				return
			}
			if info == nil {
				select {
				case <-queue.Ready:
				case <-ctx.Done():
					return
				}
				continue
			}
			if filter == nil || filter(*info) {
				select {
				case arrivals <- *info:
				case <-ctx.Done():
					return
				}
			}
		}
	}()
	return arrivals, terminal, nil
}
