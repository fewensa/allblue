package allblue

import "github.com/fewensa/allblue/go/internal/model"

type Error = model.Error

var (
	ErrInvalidArg   = model.ErrInvalidArg
	ErrNotFound     = model.ErrNotFound
	ErrPermission   = model.ErrPermission
	ErrTimeout      = model.ErrTimeout
	ErrDisconnected = model.ErrDisconnected
	ErrPacketTooBig = model.ErrPacketTooBig
	ErrUnsupported  = model.ErrUnsupported
	ErrBusy         = model.ErrBusy
)
