package model

import (
	"errors"
	"fmt"
	"os"
)

var (
	ErrInvalidArg   = errors.New("invalid argument")
	ErrNotFound     = errors.New("device not found")
	ErrPermission   = errors.New("permission denied")
	ErrTimeout      = os.ErrDeadlineExceeded
	ErrDisconnected = errors.New("device disconnected")
	ErrPacketTooBig = errors.New("packet too big")
	ErrUnsupported  = errors.New("unsupported operation")
	ErrBusy         = errors.New("device busy")
)

type Error struct {
	Code    int32
	OSError int
	Message string
}

func (e *Error) Error() string { return fmt.Sprintf("allblue (%d): %s", e.Code, e.Message) }
func (e *Error) Unwrap() error {
	switch e.Code {
	case -1:
		return ErrInvalidArg
	case -2:
		return ErrNotFound
	case -3:
		return ErrPermission
	case -4:
		return ErrTimeout
	case -5:
		return ErrDisconnected
	case -6:
		return ErrPacketTooBig
	case -7:
		return ErrUnsupported
	case -8:
		return ErrBusy
	}
	return nil
}
