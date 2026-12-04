package allblue

import (
	"context"
	"math"
	"reflect"
	"time"

	"github.com/fewensa/allblue/go/ble"
	"github.com/fewensa/allblue/go/classic"
	"github.com/fewensa/allblue/go/internal/ffi"
	"github.com/fewensa/allblue/go/internal/model"
	"github.com/fewensa/allblue/go/serial"
	"github.com/fewensa/allblue/go/usb"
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
func Open(ctx context.Context, ep Endpoint) (*Channel, error) {
	if err := model.ContextError(ctx.Err()); err != nil {
		return nil, err
	}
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
	// Own all option values before a canceled caller can reuse them.
	switch e := ep.(type) {
	case ble.Endpoint:
		e.ProfileCandidates = append([]ble.ProfileCandidate(nil), e.ProfileCandidates...)
		if e.CustomFlow != nil {
			flow := *e.CustomFlow
			e.CustomFlow = &flow
		}
		ep = e
	case classic.Endpoint:
		ep = model.ClassicOptions(e)
	case usb.Endpoint:
		if e.AndroidFD != nil {
			fd := *e.AndroidFD
			e.AndroidFD = &fd
			ep = e
		}
	case serial.Endpoint:
		if e.AndroidFD != nil {
			fd := *e.AndroidFD
			e.AndroidFD = &fd
			ep = e
		}
	}
	var ms uint32
	if deadline, ok := ctx.Deadline(); ok {
		ms = milliseconds(time.Until(deadline))
		if ms == 0 {
			return nil, model.ContextError(context.DeadlineExceeded)
		}
	}
	type result struct {
		raw *ffi.Channel
		err error
	}
	opened := make(chan result)
	go func() {
		raw, err := ffi.Open(ep, ms)
		select {
		case opened <- result{raw, err}:
		case <-ctx.Done():
			if raw != nil {
				raw.Close()
				raw.Free()
			}
		}
	}()
	select {
	case <-ctx.Done():
		return nil, model.ContextError(ctx.Err())
	case r := <-opened:
		if err := model.ContextError(ctx.Err()); err != nil {
			if r.raw != nil {
				r.raw.Close()
				r.raw.Free()
			}
			return nil, err
		}
		if r.err != nil {
			return nil, r.err
		}
		channel := newChannel(r.raw)
		channel.ble = ep.EndpointKind() == model.Ble
		return channel, nil
	}
}
