// Package classic configures Bluetooth Classic connections.
package classic

import "github.com/fewensa/allblue/go/internal/model"

type Endpoint model.ClassicOptions

func (Endpoint) EndpointKind() model.Transport { return model.Classic }
