// Package lifetime coordinates native calls with close and final release.
package lifetime

import (
	"context"
	"sync"
)

type Owner struct {
	mu     sync.Mutex
	closed bool
	calls  sync.WaitGroup
	once   sync.Once
	done   chan struct{}
	err    error
}

func New() *Owner { return &Owner{done: make(chan struct{})} }
func (o *Owner) Start() bool {
	o.mu.Lock()
	defer o.mu.Unlock()
	if o.closed {
		return false
	}
	o.calls.Add(1)
	return true
}

func (o *Owner) Done() <-chan struct{} { return o.done }
func (o *Owner) End()                  { o.calls.Done() }
func (o *Owner) Close(stop func() error, free func()) error {
	o.once.Do(func() {
		o.mu.Lock()
		o.closed = true
		o.mu.Unlock()
		o.err = stop()
		close(o.done)
		o.calls.Wait()
		free()
	})
	return o.err
}

// Subscribe keeps the handle alive until unregister drains every callback.
func Subscribe[T any](ctx context.Context, o *Owner, disconnected <-chan struct{}, register func(func(T)) (func(), error)) <-chan T {
	out := make(chan T, 64)
	if ctx.Err() != nil || !o.Start() {
		close(out)
		return out
	}
	stop, err := register(func(v T) {
		select {
		case out <- v:
		default:
		}
	})
	if err != nil {
		o.End()
		close(out)
		return out
	}
	go func() {
		defer o.End()
		select {
		case <-ctx.Done():
		case <-o.done:
		case <-disconnected:
		}
		stop()
		close(out)
	}()
	return out
}

// Discover runs user filtering outside the native callback thread.
func Discover[T any](ctx context.Context, filter func(T) bool, register func(func(T)) (func(), error)) (<-chan T, error) {
	return DiscoverUntil(ctx, filter, func(emit func(T), _ func()) (func(), error) { return register(emit) })
}

func DiscoverUntil[T any](ctx context.Context, filter func(T) bool, register func(func(T), func()) (func(), error)) (<-chan T, error) {
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	queue := make(chan T, 64)
	stop, err := register(func(v T) {
		select {
		case queue <- v:
		default:
		}
	}, func() { close(queue) })
	if err != nil {
		return nil, err
	}
	out := make(chan T)
	go func() {
		defer close(out)
		defer stop()
		for {
			select {
			case <-ctx.Done():
				return
			case v, ok := <-queue:
				if !ok {
					return
				}
				if filter == nil || filter(v) {
					select {
					case out <- v:
					case <-ctx.Done():
						return
					}
				}
			}
		}
	}()
	return out, nil
}
