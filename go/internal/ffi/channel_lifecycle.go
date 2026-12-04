package ffi

/*
#include "bridge.h"
extern void goAllblueSubmitted(uintptr_t);
static inline void submitted_bridge(void *ctx) { goAllblueSubmitted((uintptr_t)ctx); }
static inline allblue_status_t execute_ticket(allblue_prepared_write_t *ticket, const uint8_t *data,
        size_t len, int32_t mode, const char *uuid, int32_t response, uintptr_t token, allblue_write_report_t *out) {
    allblue_write_submitted_fn callback = token ? submitted_bridge : NULL;
    if (uuid || response != -1) {
        return allblue_ble_prepared_write_report(ticket, uuid, response, mode, data, len, callback, (void*)token, out);
    }
    return allblue_prepared_write_report(ticket, data, len, mode, callback, (void*)token, out);
}
*/
import "C"

import (
	"github.com/fewensa/allblue/go/internal/model"
	"runtime/cgo"
)

func (c *Channel) DisconnectReason() *model.DisconnectReason {
	var kind C.int32_t
	if C.allblue_channel_disconnect_reason(c.ptr, &kind) != 0 || kind == 0 {
		return nil
	}
	reason := &model.DisconnectReason{Kind: model.DisconnectKind(kind)}
	err := call(func() C.allblue_status_t { return C.allblue_channel_disconnect_diagnostic(c.ptr) })
	if e, ok := err.(*model.Error); ok {
		reason.NativeStatus, reason.Message = e.Code, e.Message
	}
	return reason
}

type PreparedWrite struct{ ptr *C.allblue_prepared_write_t }

func (c *Channel) PrepareWrite() (*PreparedWrite, error) {
	ticket := new(PreparedWrite)
	err := call(func() C.allblue_status_t { return C.allblue_channel_prepare_write(c.ptr, &ticket.ptr) })
	if err != nil {
		return nil, err
	}
	return ticket, nil
}

func (c *Channel) CancelWrites() error {
	return call(func() C.allblue_status_t { return C.allblue_channel_cancel_writes(c.ptr) })
}

//export goAllblueSubmitted
func goAllblueSubmitted(token C.uintptr_t) {
	cgo.Handle(token).Value().(func())()
}

func (t *PreparedWrite) Execute(p []byte, opts model.WriteOptions, submitted func()) (model.WriteReport, error) {
	defer C.allblue_prepared_write_free(t.ptr)
	report := model.WriteReport{Outcome: model.WriteFailure, UnsubmittedBytes: len(p)}
	var a stringsArg
	defer a.free()
	uuid := a.get(opts.CharacteristicUUID)
	if a.err != nil {
		return report, a.err
	}
	response := C.int32_t(-1)
	if opts.WithResponse != nil {
		response = C.int32_t(flag(*opts.WithResponse))
	}
	var token cgo.Handle
	var callbackPanic any
	if submitted != nil {
		token = cgo.NewHandle(func() {
			defer func() { callbackPanic = recover() }()
			submitted()
		})
		defer token.Delete()
	}
	var out C.allblue_write_report_t
	out.struct_size = C.sizeof_allblue_write_report_t
	err := call(func() C.allblue_status_t {
		s := C.execute_ticket(t.ptr, bytesPtr(p), C.size_t(len(p)), C.int32_t(opts.Mode), uuid, response, C.uintptr_t(token), &out)
		if s != 0 {
			return s
		}
		report = model.WriteReport{Outcome: model.WriteOutcome(out.outcome), Confirmation: model.WriteConfirmation(out.confirmation),
			ConfirmedBytes: int(out.confirmed_bytes), UnsubmittedBytes: int(out.unsubmitted_bytes), ObservesSubmission: out.observes_submission != 0}
		if out.submitted_unknown_bytes != ^C.size_t(0) {
			n := int(out.submitted_unknown_bytes)
			report.SubmittedUnknownBytes = &n
		}
		return out.status
	})
	if callbackPanic != nil {
		panic(callbackPanic)
	}
	return report, err
}
