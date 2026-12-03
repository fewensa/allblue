package model

import (
	"context"
	"errors"
	"fmt"
	"os"
)

const (
	ErrorCodeTimeout   int32 = -4
	ErrorCodeCancelled int32 = -11
)

func ContextError(err error) error {
	switch err {
	case context.Canceled:
		return &Error{Code: ErrorCodeCancelled, Message: err.Error()}
	case context.DeadlineExceeded:
		return &Error{Code: ErrorCodeTimeout, Message: err.Error()}
	}
	return err
}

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
func (e *Error) Is(target error) bool {
	return e.Code == ErrorCodeTimeout && target == context.DeadlineExceeded
}

func (e *Error) Unwrap() error {
	switch e.Code {
	case -1:
		return ErrInvalidArg
	case -2:
		return ErrNotFound
	case -3:
		return ErrPermission
	case ErrorCodeCancelled:
		return context.Canceled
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
