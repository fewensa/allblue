// Package classic configures Bluetooth Classic connections.
package classic

import "github.com/fewensa/allblue/go/internal/model"

type Endpoint struct {
	OverflowPolicy                 model.OverflowPolicy
	DeviceID, SPPUUID, MFiProtocol string
	Secure                         bool
	ReadBufferCapacity             uint
	RingCapacity                   uint
}

func (Endpoint) EndpointKind() model.Transport { return model.Classic }
