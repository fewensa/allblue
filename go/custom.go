package allblue

import (
	"context"

	"github.com/fewensa/allblue/go/internal/ffi"
	"github.com/fewensa/allblue/go/internal/model"
)

type DriverOwnership = model.DriverOwnership
type DriverFraming = model.DriverFraming
type DriverSink = model.DriverSink
type DriverWriteControl = model.DriverWriteControl
type DriverWriteResult = model.DriverWriteResult
type CustomDriver = model.CustomDriver
type CustomGatt = model.CustomGatt
type CustomEndpoint = model.CustomEndpoint

const (
	DriverBorrowed    = model.DriverBorrowed
	DriverTransferred = model.DriverTransferred
	DriverStream      = model.DriverStream
	DriverDatagram    = model.DriverDatagram
	TransportCustom   = model.Custom
)

func openCustom(ctx context.Context, endpoint CustomEndpoint, retry *OpenRetry) (*Channel, error) {
	if retry != nil {
		var cancel context.CancelFunc
		ctx, cancel = context.WithTimeout(ctx, retry.Timeout)
		defer cancel()
	}
	if err := model.ContextError(ctx.Err()); err != nil {
		return nil, err
	}
	if ctx.Done() == nil {
		return attachCustom(ctx, endpoint)
	}

	// A custom attach is attempted once. If it settles after cancellation,
	// its channel still owns the callback and transfer cleanup.
	type outcome struct {
		channel *Channel
		err     error
	}
	result := make(chan outcome)
	go func() {
		channel, err := attachCustom(ctx, endpoint)
		select {
		case result <- outcome{channel, err}:
		case <-ctx.Done():
			if channel != nil {
				_ = channel.Close()
			}
		}
	}()
	select {
	case r := <-result:
		if err := model.ContextError(ctx.Err()); err != nil {
			if r.channel != nil {
				_ = r.channel.Close()
			}
			return nil, err
		}
		return r.channel, r.err
	case <-ctx.Done():
		return nil, model.ContextError(ctx.Err())
	}
}

func attachCustom(ctx context.Context, endpoint CustomEndpoint) (*Channel, error) {
	raw, hasGatt, err := ffi.OpenCustom(ctx, endpoint)
	if err != nil {
		return nil, err
	}
	channel := newChannel(raw)
	channel.ble = hasGatt
	return channel, nil
}
