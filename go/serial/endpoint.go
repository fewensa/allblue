// Package serial configures serial ports.
package serial

import "github.com/fewensa/allblue/go/internal/model"

type Parity uint8

const (
	ParityNone Parity = iota
	ParityOdd
	ParityEven
)

type FlowControl uint8

const (
	FlowNone FlowControl = iota
	FlowRTSCTS
	FlowXonXoff
)

type Endpoint struct {
	Path               string
	BaudRate           uint32
	DataBits, StopBits uint8
	Parity             Parity
	FlowControl        FlowControl
	AndroidFD          *int32
	VID, PID           uint16
	RingCapacity       uint
}

func (Endpoint) EndpointKind() model.Transport { return model.Serial }
