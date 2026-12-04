package allblue

import (
	"context"
	"math"
	"reflect"
	"time"

	"github.com/fewensa/allblue/go/classic"
	"github.com/fewensa/allblue/go/internal/ffi"
	"github.com/fewensa/allblue/go/internal/model"
)

func milliseconds(d time.Duration) uint32 {
	if d <= 0 {
		return 0
	}
	ms := 1 + (d-1)/time.Millisecond
	if ms > math.MaxUint32 {
		return math.MaxUint32
	}
	return uint32(ms)
}

// Open returns when the endpoint opens or ctx ends. A late native open is closed automatically.
func Open(ctx context.Context, ep Endpoint, options ...OpenOptions) (*Channel, error) {
	if len(options) > 1 {
		return nil, ErrInvalidArg
	}
	var opt OpenOptions
	if len(options) == 1 {
		opt = options[0]
	}
	return OpenWithOptions(ctx, ep, opt)
}

// OpenWithOptions prepares and opens the endpoint with a single native control.
func OpenWithOptions(ctx context.Context, ep Endpoint, opt OpenOptions) (*Channel, error) {
	if err := model.ContextError(ctx.Err()); err != nil {
		return nil, err
	}
	ep, err := endpointValue(ep)
	if err != nil {
		return nil, err
	}
	var retry *ffi.Retry
	if r := opt.Retry; r != nil {
		if err := r.validate(); err != nil {
			return nil, err
		}
		retry = &ffi.Retry{MaxAttempts: uint32(r.MaxAttempts), DelayMS: milliseconds(r.Delay), TimeoutMS: milliseconds(r.Timeout)}
	}
	if endpoint, ok := ep.(CustomEndpoint); ok {
		return openCustom(ctx, endpoint, opt.Retry)
	}
	var ms uint32
	if deadline, ok := ctx.Deadline(); ok {
		ms = milliseconds(time.Until(deadline))
		if ms == 0 {
			return nil, model.ContextError(context.DeadlineExceeded)
		}
		if retry == nil {
			retry = &ffi.Retry{MaxAttempts: 1, TimeoutMS: ms}
		} else if ms < retry.TimeoutMS {
			retry.TimeoutMS = ms
		}
	}
	control, err := ffi.NewOpenControl(ctx, retry)
	if err != nil {
		return nil, err
	}
	defer control.Free()
	if ctxErr := model.ContextError(ctx.Err()); ctxErr != nil {
		return nil, ctxErr
	}
	if endpoint, ok := ep.(classic.Endpoint); ok {
		ep = model.ClassicOptions(endpoint)
	}
	raw, err := ffi.Open(ep, ms, control, opt.Interactive)
	if ctxErr := model.ContextError(ctx.Err()); ctxErr != nil {
		if raw != nil {
			raw.Close()
			raw.Free()
		}
		return nil, ctxErr
	}
	if err != nil {
		return nil, err
	}
	channel := newChannel(raw)
	channel.ble = ep.EndpointKind() == model.Ble
	return channel, nil
}

func endpointValue(ep Endpoint) (Endpoint, error) {
	if ep == nil {
		return nil, ErrInvalidArg
	}
	if v := reflect.ValueOf(ep); v.Kind() == reflect.Pointer {
		if v.IsNil() {
			return nil, ErrInvalidArg
		}
		var ok bool
		ep, ok = v.Elem().Interface().(Endpoint)
		if !ok {
			return nil, ErrInvalidArg
		}
	}
	return ep, nil
}
