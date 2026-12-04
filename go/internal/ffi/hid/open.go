package hid

/*
#include <stdlib.h>
#include <allblue/allblue_hid.h>
*/
import "C"

import (
	"context"
	"strings"
	"time"
	"unsafe"

	"github.com/fewensa/allblue/go/internal/model"
)

type OpenControl struct {
	raw        *C.allblue_hid_open_control_t
	unregister func() bool
	done       chan struct{}
}

func NewOpenControl(ctx context.Context, retry *model.OpenRetry) (*OpenControl, error) {
	var opts *C.allblue_hid_open_retry_t
	if retry != nil {
		opts = &C.allblue_hid_open_retry_t{
			struct_size:  C.sizeof_allblue_hid_open_retry_t,
			max_attempts: C.uint32_t(retry.MaxAttempts),
			delay_ms:     C.uint32_t((retry.Delay + time.Millisecond - 1) / time.Millisecond),
			timeout_ms:   C.uint32_t((retry.Timeout + time.Millisecond - 1) / time.Millisecond),
		}
	}
	var raw *C.allblue_hid_open_control_t
	if err := call(func() C.int32_t { return C.allblue_hid_open_control_new(opts, &raw) }); err != nil {
		return nil, err
	}
	done := make(chan struct{})
	unregister := context.AfterFunc(ctx, func() {
		C.allblue_hid_open_control_cancel(raw)
		close(done)
	})
	return &OpenControl{raw, unregister, done}, nil
}

func (c *OpenControl) Free() {
	if !c.unregister() {
		<-c.done
	}
	C.allblue_hid_open_control_free(c.raw)
}

func Open(id string) (*Device, error) { return openCollection(id, nil) }

func (c *OpenControl) Open(id string) (*Device, error) { return openCollection(id, c) }

func openCollection(id string, control *OpenControl) (*Device, error) {
	if id == "" || strings.ContainsRune(id, 0) {
		return nil, model.ErrInvalidArg
	}
	key := C.CString(id)
	defer C.free(unsafe.Pointer(key))
	var raw *C.allblue_hid_device_t
	if err := call(func() C.int32_t {
		if control == nil {
			return C.allblue_hid_open(key, &raw)
		}
		return C.allblue_hid_open_with_control(key, control.raw, &raw)
	}); err != nil {
		return nil, err
	}
	return &Device{raw}, nil
}

func (c *OpenControl) OpenAndroidFD(fd int32, iface uint8) (*Device, error) {
	var raw *C.allblue_hid_device_t
	if err := call(func() C.int32_t {
		return C.allblue_hid_open_android_fd_with_control(C.int32_t(fd), C.uint8_t(iface), c.raw, &raw)
	}); err != nil {
		return nil, err
	}
	return &Device{raw}, nil
}
