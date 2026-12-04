package hid

/*
#include "bridge.h"
extern void goHidSubmitted(uintptr_t);
static inline void submitted_bridge(void *ctx) { goHidSubmitted((uintptr_t)ctx); }
static inline allblue_hid_status_t execute_output(const allblue_hid_prepared_write_t *ticket,
        uint8_t id, const uint8_t *data, size_t length, uintptr_t token, allblue_hid_write_report_t *out) {
    allblue_hid_submitted_fn submitted = token ? submitted_bridge : NULL;
    return allblue_hid_prepared_output_write_report(ticket, id, data, length, submitted, (void *)token, out);
}
*/
import "C"

import (
	"runtime/cgo"

	"github.com/fewensa/allblue/go/internal/model"
)

type PreparedOutput struct {
	ptr *C.allblue_hid_prepared_write_t
}

func (d *Device) PrepareOutput() (*PreparedOutput, error) {
	ticket := new(PreparedOutput)
	err := call(func() C.int32_t { return C.allblue_hid_prepare_output_write(d.p, &ticket.ptr) })
	if err != nil {
		return nil, err
	}
	return ticket, nil
}

func (d *Device) CancelWrites() error {
	return call(func() C.int32_t { return C.allblue_hid_cancel_writes(d.p) })
}

//export goHidSubmitted
func goHidSubmitted(token C.uintptr_t) {
	cgo.Handle(token).Value().(func())()
}

func (t *PreparedOutput) Execute(reportID byte, payload []byte, submitted func()) (model.WriteReport, error) {
	defer C.allblue_hid_prepared_write_free(t.ptr)
	var token cgo.Handle
	var callbackPanic any
	if submitted != nil {
		token = cgo.NewHandle(func() {
			defer func() { callbackPanic = recover() }()
			submitted()
		})
		defer token.Delete()
	}
	var result C.allblue_hid_write_report_t
	result.struct_size = C.sizeof_allblue_hid_write_report_t
	report := model.WriteReport{Outcome: model.WriteFailure, UnsubmittedBytes: len(payload)}
	err := call(func() C.int32_t {
		status := C.execute_output(t.ptr, C.uint8_t(reportID), ptr(payload), C.size_t(len(payload)), C.uintptr_t(token), &result)
		if status != 0 {
			return status
		}
		report = model.WriteReport{
			Outcome: model.WriteOutcome(result.outcome), Confirmation: model.WriteConfirmation(result.confirmation),
			ConfirmedBytes: int(result.confirmed_bytes), UnsubmittedBytes: int(result.unsubmitted_bytes),
			ObservesSubmission: result.observes_submission != 0,
		}
		if result.submitted_unknown_bytes != ^C.size_t(0) {
			unknown := int(result.submitted_unknown_bytes)
			report.SubmittedUnknownBytes = &unknown
		}
		return result.status
	})
	if callbackPanic != nil {
		panic(callbackPanic)
	}
	return report, err
}
