package allblue

import (
	"context"
	"errors"
	"strings"
	"time"
	"unicode/utf8"

	"github.com/fewensa/allblue/go/internal/ffi"
)

// PairingPromptKind identifies the reply expected by the native pairing host.
type PairingPromptKind int32

const (
	PairingRequestPIN PairingPromptKind = iota + 1
	PairingConfirm
	PairingDisplayPIN
)

// PairingPrompt describes the exact device and challenge sent by the host.
type PairingPrompt struct {
	Kind       PairingPromptKind
	DeviceID   string
	Passkey    *uint32
	DisplayPIN string
}

type PairingReply struct {
	decision int32
	pin      string
}

func RejectPairing() PairingReply { return PairingReply{} }
func AcceptPairing() PairingReply { return PairingReply{decision: 1} }
func SupplyPairingPIN(pin string) PairingReply {
	return PairingReply{decision: 2, pin: pin}
}
func CancelPairing() PairingReply { return PairingReply{decision: -11} }

type PairingHandler func(context.Context, PairingPrompt) (PairingReply, error)

type PairingOptions struct {
	Handler PairingHandler
	// Timeout defaults to 30 seconds. An earlier context deadline takes precedence.
	Timeout time.Duration
}

// WithPairing attaches a handler to a PairAccessRequest. Passive queries ignore it.
func (r AccessRequest) WithPairing(options PairingOptions) AccessRequest {
	r.pairing = &options
	return r
}

func evaluatePairing(ctx context.Context, request AccessRequest) (ffi.AccessOutcome, error) {
	options := request.pairing
	if request.Operation != AccessPair || options.Handler == nil || options.Timeout < 0 {
		return ffi.AccessOutcome{}, ErrInvalidArg
	}
	timeout := options.Timeout
	if timeout == 0 {
		timeout = 30 * time.Second
	}
	if deadline, ok := ctx.Deadline(); ok {
		timeout = min(timeout, time.Until(deadline))
		if timeout <= 0 {
			return ffi.AccessOutcome{State: int32(AccessTimeout)}, nil
		}
	}
	dialog, err := ffi.NewPairingDialog(milliseconds(timeout))
	if err != nil {
		return ffi.AccessOutcome{}, err
	}
	defer dialog.Free()
	handlerCtx, stopHandler := context.WithCancel(ctx)
	defer stopHandler()

	type operationResult struct {
		outcome ffi.AccessOutcome
		err     error
	}
	done := make(chan operationResult, 1)
	go func() {
		outcome, err := ffi.EvaluateAccess(int32(request.Operation), request.Transport, request.Endpoint, nil, dialog, true)
		done <- operationResult{outcome, err}
	}()
	readResult := func(result operationResult) (ffi.AccessOutcome, error) {
		if errors.Is(result.err, ErrUnsupported) {
			return ffi.AccessOutcome{State: int32(AccessUnsupported)}, nil
		}
		return result.outcome, result.err
	}
	stop := func(err error) (ffi.AccessOutcome, error) {
		dialog.Cancel()
		result := <-done
		if result.outcome.Descriptor != nil {
			_ = result.outcome.Descriptor.Close()
		}
		return ffi.AccessOutcome{}, err
	}

	type response struct {
		ticket uint64
		reply  PairingReply
		err    error
	}
	replies := make(chan response, 1)
	ticker := time.NewTicker(10 * time.Millisecond)
	defer ticker.Stop()
	for {
		select {
		case result := <-done:
			return readResult(result)
		case <-ctx.Done():
			return stop(ctx.Err())
		case response := <-replies:
			if response.err != nil {
				return stop(response.err)
			}
			if err := dialog.Reply(response.ticket, response.reply.decision, response.reply.pin); err != nil {
				if pairingEnded(err) {
					return readResult(<-done)
				}
				return stop(err)
			}
		case <-ticker.C:
			prompt, err := dialog.Take()
			if err != nil {
				if pairingEnded(err) {
					return readResult(<-done)
				}
				return stop(err)
			}
			if prompt != nil {
				challenge := PairingPrompt{PairingPromptKind(prompt.Kind), prompt.DeviceID, prompt.Passkey, prompt.DisplayPIN}
				if !validPairingPrompt(challenge) {
					return stop(ErrInvalidArg)
				}
				go func(ticket uint64, challenge PairingPrompt) {
					reply, err := options.Handler(handlerCtx, challenge)
					if err == nil && !validPairingReply(challenge.Kind, reply) {
						err = ErrInvalidArg
					}
					replies <- response{ticket, reply, err}
				}(prompt.Ticket, challenge)
			}
		}
	}
}

func validPairingPrompt(p PairingPrompt) bool {
	return p.DeviceID != "" && (p.Kind == PairingRequestPIN || p.Kind == PairingConfirm ||
		(p.Kind == PairingDisplayPIN && p.DisplayPIN != ""))
}

func validPairingReply(kind PairingPromptKind, reply PairingReply) bool {
	switch reply.decision {
	case 0, -11:
		return true
	case 1:
		return kind != PairingRequestPIN
	case 2:
		return kind == PairingRequestPIN && len(reply.pin) > 0 && len(reply.pin) <= 255 &&
			utf8.ValidString(reply.pin) && !strings.ContainsRune(reply.pin, 0)
	default:
		return false
	}
}

func pairingEnded(err error) bool {
	return errors.Is(err, ErrNotFound) || errors.Is(err, context.Canceled) || errors.Is(err, context.DeadlineExceeded)
}
