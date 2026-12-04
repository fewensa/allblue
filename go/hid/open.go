package hid

import (
	"context"

	native "github.com/fewensa/allblue/go/internal/ffi/hid"
	"github.com/fewensa/allblue/go/internal/model"
)

type OpenRetry = model.OpenRetry

// Open opens a selected HID collection. With no retry policy it attempts once.
func Open(d Info, retry ...OpenRetry) (*Device, error) {
	return OpenContext(context.Background(), d, retry...)
}

// OpenContext cancels acquisition when ctx ends.
func OpenContext(ctx context.Context, d Info, retry ...OpenRetry) (*Device, error) {
	id := d.ID
	if id == "" {
		id = d.Path
	}
	return openHID(ctx, retry, func(control *native.OpenControl) (*native.Device, error) {
		return control.Open(id)
	})
}

// OpenAndroidFD borrows an already-authorized USB descriptor for this call.
func OpenAndroidFD(ctx context.Context, fd int32, iface uint8, retry ...OpenRetry) (*Device, error) {
	return openHID(ctx, retry, func(control *native.OpenControl) (*native.Device, error) {
		return control.OpenAndroidFD(fd, iface)
	})
}

func openHID(ctx context.Context, retries []OpenRetry, open func(*native.OpenControl) (*native.Device, error)) (*Device, error) {
	if err := model.ContextError(ctx.Err()); err != nil {
		return nil, err
	}
	var retry *OpenRetry
	switch len(retries) {
	case 0:
	case 1:
		retry = &retries[0]
		if err := retry.Validate(); err != nil {
			return nil, err
		}
	default:
		return nil, model.ErrInvalidArg
	}
	control, err := native.NewOpenControl(ctx, retry)
	if err != nil {
		return nil, err
	}
	defer control.Free()
	raw, err := open(control)
	if cancelled := model.ContextError(ctx.Err()); cancelled != nil {
		if raw != nil {
			raw.Free()
		}
		return nil, cancelled
	}
	if err != nil {
		return nil, err
	}
	return newDevice(raw), nil
}
