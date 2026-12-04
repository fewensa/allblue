package ffi

/*
#include "custom_bridge.h"
*/
import "C"

import (
	"bytes"
	"context"
	"errors"
	"io"
	"runtime/cgo"
	"sync"
	"unsafe"

	"github.com/fewensa/allblue/go/internal/model"
)

type driverAttachment struct {
	driver    model.CustomDriver
	gatt      model.CustomGatt
	sink      *driverSink
	token     cgo.Handle
	destroyed sync.Once
}

func OpenCustom(ctx context.Context, ep model.CustomEndpoint) (*Channel, bool, error) {
	if err := model.ContextError(ctx.Err()); err != nil {
		return nil, false, err
	}
	if ep.Driver == nil {
		return nil, false, model.ErrInvalidArg
	}
	if ep.Ownership == model.DriverTransferred {
		if _, ok := ep.Driver.(io.Closer); !ok {
			return nil, false, model.ErrInvalidArg
		}
	}
	gatt, hasGatt := ep.Driver.(model.CustomGatt)
	observesMTU := hasGatt && gatt.ObservesMTU()
	if err := model.ContextError(ctx.Err()); err != nil {
		return nil, false, err
	}
	capacity := ep.ReadBufferCapacity
	if capacity == 0 {
		capacity = 64 * 1024
	}
	attachment := &driverAttachment{driver: ep.Driver, gatt: gatt}
	attachment.token = cgo.NewHandle(attachment)
	var ptr *C.allblue_channel_t
	err := call(func() C.allblue_status_t {
		return C.open_driver(C.uintptr_t(attachment.token), C.int32_t(ep.Ownership), C.int32_t(ep.Framing),
			C.int32_t(ep.Confirmation), flag(ep.ObservesSubmission), C.size_t(capacity), C.int32_t(ep.WriteMode),
			flag(hasGatt), flag(observesMTU), &ptr)
	})
	if err != nil {
		// Native validation can fail before it accepts the callback context.
		attachment.release()
		return nil, false, err
	}
	return &Channel{ptr: ptr}, hasGatt, nil
}

func attachFrom(token C.uintptr_t) *driverAttachment {
	return cgo.Handle(token).Value().(*driverAttachment)
}

func (a *driverAttachment) release() {
	a.destroyed.Do(a.token.Delete)
}

func driverStatus(fn func() error) (code C.allblue_status_t) {
	defer func() {
		if recover() != nil {
			code = C.ALLBLUE_ERR_IO
		}
	}()
	err := fn()
	if err == nil {
		return C.ALLBLUE_OK
	}
	var native *model.Error
	if errors.As(err, &native) && native.Code < 0 {
		return C.allblue_status_t(native.Code)
	}
	switch {
	case errors.Is(err, model.ErrInvalidArg):
		return C.ALLBLUE_ERR_INVALID_ARG
	case errors.Is(err, model.ErrNotFound):
		return C.ALLBLUE_ERR_NOT_FOUND
	case errors.Is(err, model.ErrPermission):
		return C.ALLBLUE_ERR_PERMISSION
	case errors.Is(err, model.ErrTimeout):
		return C.ALLBLUE_ERR_TIMEOUT
	case errors.Is(err, model.ErrDisconnected):
		return C.ALLBLUE_ERR_DISCONNECTED
	case errors.Is(err, model.ErrPacketTooBig):
		return C.ALLBLUE_ERR_PACKET_TOO_BIG
	case errors.Is(err, model.ErrUnsupported):
		return C.ALLBLUE_ERR_UNSUPPORTED
	case errors.Is(err, model.ErrBusy):
		return C.ALLBLUE_ERR_BUSY
	case errors.Is(err, context.Canceled):
		return C.ALLBLUE_ERR_CANCELLED
	default:
		return C.ALLBLUE_ERR_IO
	}
}

//export goDriverAttach
func goDriverAttach(token C.uintptr_t, sink *C.allblue_custom_sink_t) C.allblue_status_t {
	return driverStatus(func() error {
		a := attachFrom(token)
		a.sink = &driverSink{ptr: sink}
		return a.driver.Attach(a.sink)
	})
}

//export goDriverDetach
func goDriverDetach(token C.uintptr_t) {
	driverStatus(func() error {
		a := attachFrom(token)
		defer a.sink.detach()
		a.driver.Detach(a.sink)
		return nil
	})
}

//export goDriverDestroy
func goDriverDestroy(token C.uintptr_t) {
	attachFrom(token).release()
}

//export goDriverClose
func goDriverClose(token C.uintptr_t) C.allblue_status_t {
	return driverStatus(func() error {
		return attachFrom(token).driver.(io.Closer).Close()
	})
}

//export goDriverPacketSize
func goDriverPacketSize(token C.uintptr_t) C.size_t {
	size := 0
	driverStatus(func() error {
		size = attachFrom(token).driver.MaxPacketSize()
		return nil
	})
	return C.size_t(max(0, size))
}

//export goDriverReady
func goDriverReady(token C.uintptr_t) C.uint8_t {
	ready := false
	driverStatus(func() error {
		ready = attachFrom(token).driver.WriteReady()
		return nil
	})
	return flag(ready)
}

type writeControl struct {
	lock sync.RWMutex
	ptr  *C.allblue_custom_write_t
}

func (c *writeControl) expire() {
	c.lock.Lock()
	c.ptr = nil
	c.lock.Unlock()
}

func (c *writeControl) Cancelled() bool {
	c.lock.RLock()
	defer c.lock.RUnlock()
	return c.ptr == nil || C.driver_cancelled(c.ptr) != 0
}

func (c *writeControl) Submitted() {
	c.lock.RLock()
	defer c.lock.RUnlock()
	if c.ptr != nil {
		C.driver_submitted(c.ptr)
	}
}

//export goDriverWrite
func goDriverWrite(token C.uintptr_t, data *C.uint8_t, length C.size_t,
	raw *C.allblue_custom_write_t, count *C.size_t, uncertain *C.uint8_t) C.allblue_status_t {
	return driverStatus(func() error {
		control := &writeControl{ptr: raw}
		defer control.expire()
		payload := bytes.Clone(unsafe.Slice((*byte)(unsafe.Pointer(data)), int(length)))
		result, err := attachFrom(token).driver.WritePacket(payload, control)
		if result.ConfirmedBytes < 0 || result.ConfirmedBytes > len(payload) {
			return model.ErrInvalidArg
		}
		*count = C.size_t(result.ConfirmedBytes)
		*uncertain = flag(result.DeliveryUnknown)
		return err
	})
}
