package ffi

/*
#include <allblue/allblue.h>
#include <errno.h>
#if defined(__linux__)
#include <fcntl.h>
#endif

static inline int duplicate_access_fd(int fd) {
#if defined(__linux__)
    return fcntl(fd, F_DUPFD_CLOEXEC, 0);
#else
    (void)fd;
    errno = EINVAL;
    return -1;
#endif
}

static inline allblue_status_t evaluate_access(int32_t operation, int32_t transport,
    int32_t kind, const void *typed, const allblue_open_control_t *control,
    const allblue_pairing_dialog_t *dialog, uint8_t interactive, allblue_access_result_t **out) {
    allblue_endpoint_t endpoint = {sizeof(endpoint), kind, typed};
    allblue_ble_open_opts_t ble_template;
    if (operation == 3 && kind == 1 && typed) {
        ble_template = *(const allblue_ble_open_opts_t *)typed;
        if (!ble_template.device_id) {
            ble_template.device_id = "";
        }
        endpoint.options = &ble_template;
    }
    allblue_access_request_t request = {
        .struct_size = sizeof(request), .operation = operation, .transport = transport,
        .endpoint = typed ? &endpoint : NULL, .control = control,
    };
    if (dialog) return (allblue_status_t)allblue_request_access_with_pairing_dialog(&request, dialog, out);
    return interactive ? allblue_request_access(&request, out) : allblue_access_status(&request, out);
}
*/
import "C"

import (
	"errors"
	"os"
	"unsafe"

	"github.com/fewensa/allblue/go/internal/model"
	"github.com/fewensa/allblue/go/serial"
	"github.com/fewensa/allblue/go/usb"
)

type AccessOutcome struct {
	Message    string
	State      int32
	Endpoint   model.Endpoint
	Descriptor *os.File
}

func EvaluateAccess(operation int32, transport model.Transport, ep model.Endpoint, control *OpenControl, dialog *PairingDialog, interactive bool) (AccessOutcome, error) {
	var raw *C.allblue_access_result_t
	var kind int
	var rawControl *C.allblue_open_control_t
	var rawDialog *C.allblue_pairing_dialog_t
	if control != nil {
		rawControl = control.ptr
	}
	if dialog != nil {
		rawDialog = dialog.ptr
	}
	evaluate := func(wireKind int, opts unsafe.Pointer) C.allblue_status_t {
		kind = wireKind
		return C.evaluate_access(C.int32_t(operation), C.int32_t(transport), C.int32_t(kind), opts,
			rawControl, rawDialog, flag(interactive), &raw)
	}
	var err error
	if ep == nil {
		err = call(func() C.allblue_status_t { return evaluate(0, nil) })
	} else {
		flow, marshalErr := withEndpoint(ep, 0, evaluate)
		if flow != 0 {
			defer flow.Delete()
		}
		err = marshalErr
	}
	if err != nil {
		return AccessOutcome{}, err
	}
	if raw == nil {
		return AccessOutcome{}, errors.New("allblue: missing native access result")
	}
	defer C.allblue_access_result_free(raw)
	state := int32(C.allblue_access_result_status(raw))
	if state != 0 {
		return AccessOutcome{State: state, Message: C.GoString(C.allblue_access_result_message(raw))}, nil
	}
	target := C.allblue_access_result_endpoint(raw)
	if target == nil {
		return AccessOutcome{State: state}, nil
	}
	if ep == nil || target.kind != C.int32_t(kind) || target.options == nil {
		return AccessOutcome{}, errors.New("allblue: invalid native access endpoint")
	}
	endpoint, descriptor, err := resolveAccess(ep, target.options)
	return AccessOutcome{State: state, Endpoint: endpoint, Descriptor: descriptor}, err
}

func resolveAccess(ep model.Endpoint, opts unsafe.Pointer) (model.Endpoint, *os.File, error) {
	switch target := ep.(type) {
	case model.BleEndpoint:
		target.DeviceID = C.GoString((*C.allblue_ble_open_opts_t)(opts).device_id)
		return target, nil, nil
	case model.ClassicOptions:
		raw := (*C.allblue_classic_open_opts_t)(opts)
		target.DeviceID, target.MFiProtocol = C.GoString(raw.device_id), C.GoString(raw.mfi_protocol)
		return target, nil, nil
	case usb.Endpoint:
		raw := (*C.allblue_usb_open_opts_t)(opts)
		target.DeviceID = C.GoString(raw.device_id)
		file, fd, err := accessDescriptor(raw.android_fd)
		target.AndroidFD = fd
		return target, file, err
	case serial.Endpoint:
		raw := (*C.allblue_serial_open_opts_t)(opts)
		target.Path = C.GoString(raw.path)
		file, fd, err := accessDescriptor(raw.android_fd)
		target.AndroidFD = fd
		return target, file, err
	default:
		return ep, nil, nil
	}
}

func accessDescriptor(native C.int32_t) (*os.File, *int32, error) {
	if native < 0 {
		return nil, nil, nil
	}
	duplicate, err := C.duplicate_access_fd(C.int(native))
	if duplicate < 0 {
		return nil, nil, &os.SyscallError{Syscall: "fcntl", Err: err}
	}
	fd := int32(duplicate)
	return os.NewFile(uintptr(fd), "allblue-access"), &fd, nil
}
