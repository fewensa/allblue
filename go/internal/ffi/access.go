package ffi

/*
#include <allblue/allblue.h>
static inline allblue_status_t evaluate_access(int32_t operation, int32_t transport,
    int32_t kind, const void *typed, const allblue_open_control_t *control,
    uint8_t interactive, allblue_access_result_t **out) {
    allblue_endpoint_t endpoint = {sizeof(endpoint), kind, typed};
    allblue_access_request_t request = {
        .struct_size = sizeof(request), .operation = operation, .transport = transport,
        .endpoint = typed ? &endpoint : NULL, .control = control,
    };
    return interactive ? allblue_request_access(&request, out) : allblue_access_status(&request, out);
}
*/
import "C"

import (
	"errors"
	"unsafe"

	"github.com/fewensa/allblue/go/classic"
	"github.com/fewensa/allblue/go/internal/model"
	"github.com/fewensa/allblue/go/serial"
	"github.com/fewensa/allblue/go/usb"
)

func EvaluateAccess(operation int32, transport model.Transport, ep model.Endpoint, control *OpenControl, interactive bool) (int32, model.Endpoint, error) {
	var raw *C.allblue_access_result_t
	var kind int
	evaluate := func(wireKind int, opts unsafe.Pointer) C.allblue_status_t {
		kind = wireKind
		return C.evaluate_access(C.int32_t(operation), C.int32_t(transport), C.int32_t(kind), opts,
			control.ptr, flag(interactive), &raw)
	}
	var err error
	if ep == nil {
		err = call(func() C.allblue_status_t { return evaluate(0, nil) })
	} else {
		flow, marshalErr := withEndpoint(ep, 0, evaluate)
		if flow != 0 {
			flow.Delete()
		}
		err = marshalErr
	}
	if err != nil {
		return 0, nil, err
	}
	if raw == nil {
		return 0, nil, errors.New("allblue: missing native access result")
	}
	defer C.allblue_access_result_free(raw)
	state := int32(C.allblue_access_result_status(raw))
	if state != 0 {
		return state, nil, nil
	}
	target := C.allblue_access_result_endpoint(raw)
	if target == nil {
		return state, nil, nil
	}
	if ep == nil || target.kind != C.int32_t(kind) || target.options == nil {
		return 0, nil, errors.New("allblue: invalid native access endpoint")
	}
	return state, resolveAccess(ep, target.options), nil
}

func resolveAccess(ep model.Endpoint, opts unsafe.Pointer) model.Endpoint {
	switch target := ep.(type) {
	case model.BleEndpoint:
		target.DeviceID = C.GoString((*C.allblue_ble_open_opts_t)(opts).device_id)
		return target
	case classic.Endpoint:
		raw := (*C.allblue_classic_open_opts_t)(opts)
		target.DeviceID, target.MFiProtocol = C.GoString(raw.device_id), C.GoString(raw.mfi_protocol)
		return target
	case usb.Endpoint:
		target.DeviceID = C.GoString((*C.allblue_usb_open_opts_t)(opts).device_id)
		return target
	case serial.Endpoint:
		target.Path = C.GoString((*C.allblue_serial_open_opts_t)(opts).path)
		return target
	default:
		return ep
	}
}
