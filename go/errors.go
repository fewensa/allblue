package allblue

import "github.com/fewensa/allblue/go/internal/model"

type Error = model.Error

const (
	ErrorCodeCancelled = model.ErrorCodeCancelled
	ErrorCodeTimeout   = model.ErrorCodeTimeout
)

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
