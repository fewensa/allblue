package ffi

/*
#include <allblue/allblue.h>
static inline allblue_status_t controlled_open(int32_t kind, const void *typed,
    uint8_t interactive, const allblue_open_control_t *control, allblue_channel_t **out) {
    allblue_endpoint_t endpoint = {sizeof(endpoint), kind, typed};
    allblue_open_options_t options = {sizeof(options), interactive, control};
    return allblue_open_with_options(&endpoint, &options, out);
}
*/
import "C"

import (
	"context"
	"unsafe"
)

// Retry contains validated millisecond values for the common native policy.
type Retry struct{ MaxAttempts, DelayMS, TimeoutMS uint32 }

type OpenControl struct {
	ptr        *C.allblue_open_control_t
	stopCancel func() bool
	cancelDone chan struct{}
}

func NewOpenControl(ctx context.Context, retry *Retry) (*OpenControl, error) {
	var options *C.allblue_open_retry_t
	if retry != nil {
		options = &C.allblue_open_retry_t{
			struct_size:  C.sizeof_allblue_open_retry_t,
			max_attempts: C.uint32_t(retry.MaxAttempts),
			delay_ms:     C.uint32_t(retry.DelayMS),
			timeout_ms:   C.uint32_t(retry.TimeoutMS),
		}
	}
	var ptr *C.allblue_open_control_t
	if err := call(func() C.allblue_status_t { return C.allblue_open_control_new(options, &ptr) }); err != nil {
		return nil, err
	}
	control := &OpenControl{ptr: ptr, cancelDone: make(chan struct{})}
	control.stopCancel = context.AfterFunc(ctx, func() {
		C.allblue_open_control_cancel(ptr)
		close(control.cancelDone)
	})
	return control, nil
}

func (c *OpenControl) Free() {
	if !c.stopCancel() {
		<-c.cancelDone
	}
	C.allblue_open_control_free(c.ptr)
}

func (c *OpenControl) open(kind int, typed unsafe.Pointer, interactive bool, out **C.allblue_channel_t) C.allblue_status_t {
	return C.controlled_open(C.int32_t(kind), typed, flag(interactive), c.ptr, out)
}
