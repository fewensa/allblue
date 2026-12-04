package model

type DisconnectKind int32

const (
	DisconnectLocalClose DisconnectKind = iota + 1
	DisconnectDeviceRemoved
	DisconnectBluetoothLinkLost
	DisconnectNetworkLost
	DisconnectPeerClosed
	DisconnectTransportError
	DisconnectUnknown
)

type DisconnectReason struct {
	Kind         DisconnectKind
	NativeStatus int32
	Message      string
}

type WriteOutcome int32

const (
	WriteSuccess WriteOutcome = iota
	WriteFailure
	WriteCancelled
)

type WriteConfirmation int32

const (
	WriteDriverAccepted WriteConfirmation = iota
	WriteOSAccepted
	WritePeerAcknowledged
)

type WriteReport struct {
	Outcome               WriteOutcome
	Confirmation          WriteConfirmation
	ConfirmedBytes        int
	SubmittedUnknownBytes *int
	UnsubmittedBytes      int
	ObservesSubmission    bool
}
type WriteOptions struct {
	Mode               WriteMode
	CharacteristicUUID string
	WithResponse       *bool
}
