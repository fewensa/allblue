package hid

import "github.com/fewensa/allblue/go/internal/model"

type WriteReport struct {
	ReportID byte
	model.WriteReport
}

type WriteOutcome = model.WriteOutcome
type WriteConfirmation = model.WriteConfirmation

const (
	WriteSuccess        = model.WriteSuccess
	WriteFailure        = model.WriteFailure
	WriteCancelled      = model.WriteCancelled
	WriteDriverAccepted = model.WriteDriverAccepted
	WriteOSAccepted     = model.WriteOSAccepted
)

// WriteReport sends one output report. Byte counts exclude its ID and OS padding.
// The optional callback runs once before return when submission is observable.
func (d *Device) WriteReport(reportID byte, payload []byte, onSubmitted func()) (WriteReport, error) {
	failed := WriteReport{reportID, model.WriteReport{Outcome: WriteFailure, UnsubmittedBytes: len(payload)}}
	if !d.owner.Start() {
		return failed, ErrDisconnected
	}
	ticket, err := d.raw.PrepareOutput()
	d.owner.End()
	if err != nil {
		return failed, err
	}
	report, err := ticket.Execute(reportID, payload, onSubmitted)
	return WriteReport{reportID, report}, err
}

// CancelWrites cuts off already admitted output reports.
func (d *Device) CancelWrites() error {
	if !d.owner.Start() {
		return ErrDisconnected
	}
	defer d.owner.End()
	return d.raw.CancelWrites()
}
