package lifetime

import "context"

type StateWatcher interface {
	Next() (bool, bool)
	Stop()
	Free()
}

// DiscoveryStates drains the native read and concurrent stop before freeing the watcher.
func DiscoveryStates(ctx context.Context, watch StateWatcher) <-chan bool {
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
	return states
}
