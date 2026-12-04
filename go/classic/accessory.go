package classic

import (
	"context"
	"io"
	"time"

	"github.com/fewensa/allblue/go/internal/ffi"
	"github.com/fewensa/allblue/go/internal/lifetime"
	"github.com/fewensa/allblue/go/internal/model"
)

type AccessoryDevice = model.AccessoryDevice
type AccessoryEvent = model.AccessoryEvent

// ShowAccessoryPicker shows the iOS picker. After success, refresh Classic devices
// and use the exact connection ID selected by the app.
func ShowAccessoryPicker(ctx context.Context) error {
	if err := ctx.Err(); err != nil {
		return model.ContextError(err)
	}
	timeout := 60 * time.Second
	if deadline, ok := ctx.Deadline(); ok {
		timeout = min(timeout, time.Until(deadline))
		if timeout <= 0 {
			return model.ContextError(context.DeadlineExceeded)
		}
	}
	finished := make(chan error, 1)
	go func() {
		if ctx.Err() == nil {
			finished <- ffi.ShowAccessoryPicker(uint32((timeout + time.Millisecond - 1) / time.Millisecond))
		}
	}()
	select {
	case <-ctx.Done():
		return model.ContextError(ctx.Err())
	case err := <-finished:
		if ctx.Err() != nil {
			return model.ContextError(ctx.Err())
		}
		return err
	}
}

type AccessoryWatcher struct {
	raw        *ffi.AccessoryWatcher
	owner      *lifetime.Owner
	ctx        context.Context
	unregister func() bool
}

// WatchAccessories observes subsequent events. Query Classic devices for the initial snapshot.
func WatchAccessories(ctx context.Context) (*AccessoryWatcher, error) {
	if err := ctx.Err(); err != nil {
		return nil, model.ContextError(err)
	}
	raw, err := ffi.WatchAccessories()
	if err != nil {
		return nil, err
	}
	watch := &AccessoryWatcher{raw: raw, owner: lifetime.New(), ctx: ctx}
	watch.unregister = context.AfterFunc(ctx, watch.closeNative)
	return watch, nil
}

// Next waits for an attachment or removal. It returns io.EOF after Close.
func (w *AccessoryWatcher) Next() (AccessoryEvent, error) {
	if err := w.ctx.Err(); err != nil {
		return AccessoryEvent{}, model.ContextError(err)
	}
	if !w.owner.Start() {
		return AccessoryEvent{}, io.EOF
	}
	defer w.owner.End()
	event, available, err := w.raw.Next()
	if ctxErr := w.ctx.Err(); ctxErr != nil {
		return AccessoryEvent{}, model.ContextError(ctxErr)
	}
	if err != nil {
		return AccessoryEvent{}, err
	}
	if !available {
		return AccessoryEvent{}, io.EOF
	}
	return event, nil
}

// Close unregisters the observer and wakes readers. It may be called more than once.
func (w *AccessoryWatcher) Close() error {
	w.unregister()
	w.closeNative()
	return nil
}

func (w *AccessoryWatcher) closeNative() {
	_ = w.owner.Close(func() error { w.raw.Stop(); return nil }, w.raw.Free)
}
