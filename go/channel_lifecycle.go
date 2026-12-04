package allblue

import (
	"github.com/fewensa/allblue/go/internal/model"
)

type DisconnectKind = model.DisconnectKind
type DisconnectReason = model.DisconnectReason

const (
	DisconnectLocalClose        = model.DisconnectLocalClose
	DisconnectDeviceRemoved     = model.DisconnectDeviceRemoved
	DisconnectBluetoothLinkLost = model.DisconnectBluetoothLinkLost
	DisconnectNetworkLost       = model.DisconnectNetworkLost
	DisconnectPeerClosed        = model.DisconnectPeerClosed
	DisconnectTransportError    = model.DisconnectTransportError
	DisconnectUnknown           = model.DisconnectUnknown
)

// DisconnectReason returns a copy of the first observed cause, or nil while connected.
func (c *Channel) DisconnectReason() *DisconnectReason {
	c.reasonMu.RLock()
	defer c.reasonMu.RUnlock()
	if !c.released {
		return c.raw.DisconnectReason()
	}
	if c.terminal == nil {
		return nil
	}
	reason := *c.terminal
	return &reason
}

type WriteOptions = model.WriteOptions
type WriteReport = model.WriteReport
type WriteOutcome = model.WriteOutcome
type WriteConfirmation = model.WriteConfirmation

const (
	WriteSuccess          = model.WriteSuccess
	WriteFailure          = model.WriteFailure
	WriteCancelled        = model.WriteCancelled
	WriteDriverAccepted   = model.WriteDriverAccepted
	WriteOSAccepted       = model.WriteOSAccepted
	WritePeerAcknowledged = model.WritePeerAcknowledged
)

// WriteReport retains confirmed progress on operational error. SubmittedUnknownBytes
// is nil when the backend cannot measure that count. onSubmitted may be nil.
func (c *Channel) WriteReport(p []byte, onSubmitted func(), options ...WriteOptions) (WriteReport, error) {
	failed := WriteReport{Outcome: WriteFailure, UnsubmittedBytes: len(p)}
	if len(options) > 1 {
		return failed, ErrInvalidArg
	}
	var opts WriteOptions
	if len(options) == 1 {
		opts = options[0]
	}
	if !c.owner.Start() {
		return failed, ErrDisconnected
	}
	ticket, err := c.raw.PrepareWrite()
	c.owner.End()
	if err != nil {
		return failed, err
	}
	return ticket.Execute(p, opts, onSubmitted)
}

// CancelWrites cuts off writes admitted to this channel. New calls can still write.
func (c *Channel) CancelWrites() error {
	if !c.owner.Start() {
		return ErrDisconnected
	}
	defer c.owner.End()
	return c.raw.CancelWrites()
}
