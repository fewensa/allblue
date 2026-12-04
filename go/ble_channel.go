package allblue

import (
	"context"
	"github.com/fewensa/allblue/go/ble"
	"github.com/fewensa/allblue/go/internal/model"
	"time"
)

// BLEChannel is the optional GATT capability returned by BLE.
type BLEChannel interface {
	ReadCharacteristic(context.Context, string, string, time.Duration) ([]byte, error)
	MTU() (ble.MTU, error)
	WatchMTU(context.Context) (<-chan ble.MTU, error)
	ProfileInfo() (ble.ProfileInfo, error)
}

// BLE narrows a channel opened from a BLE endpoint.
func (c *Channel) BLE() (BLEChannel, bool) {
	if !c.ble {
		return nil, false
	}
	return c, true
}

// ReadCharacteristic reads the attribute once. An empty service UUID searches all services.
func (c *Channel) ReadCharacteristic(ctx context.Context, characteristicUUID, serviceUUID string, timeout time.Duration) ([]byte, error) {
	if err := model.ContextError(ctx.Err()); err != nil {
		return nil, err
	}
	if timeout < 0 {
		return nil, ErrInvalidArg
	}
	if d, ok := ctx.Deadline(); ok {
		timeout = min(timeout, max(0, time.Until(d)))
	}
	if !c.owner.Start() {
		return nil, ErrDisconnected
	}
	type reply struct {
		data []byte
		err  error
	}
	result := make(chan reply, 1)
	go func() {
		defer c.owner.End()
		data, err := c.raw.ReadCharacteristic(serviceUUID, characteristicUUID, milliseconds(timeout))
		result <- reply{data, err}
	}()
	select {
	case <-ctx.Done():
		return nil, model.ContextError(ctx.Err())
	case r := <-result:
		return r.data, r.err
	}
}

func (c *Channel) MTU() (ble.MTU, error) {
	if !c.owner.Start() {
		return ble.MTU{}, ErrDisconnected
	}
	defer c.owner.End()
	return c.raw.MTU()
}
func (c *Channel) WatchMTU(ctx context.Context) (<-chan ble.MTU, error) {
	if !c.owner.Start() {
		return nil, ErrDisconnected
	}
	defer c.owner.End()
	return c.raw.WatchMTU(ctx, c.owner.Done())
}
func (c *Channel) ProfileInfo() (ble.ProfileInfo, error) {
	if !c.owner.Start() {
		return ble.ProfileInfo{}, ErrDisconnected
	}
	defer c.owner.End()
	return c.raw.ProfileInfo()
}
