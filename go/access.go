package allblue

import (
	"context"
	"errors"
	"os"
	"time"

	"github.com/fewensa/allblue/go/classic"
	"github.com/fewensa/allblue/go/internal/ffi"
	"github.com/fewensa/allblue/go/internal/model"
)

type AccessOperation int32

const (
	AccessDiscover AccessOperation = iota + 1
	AccessOpen
	AccessSelect
	AccessPair
	AccessLocalNetwork
)

type AccessState int32

const (
	AccessReady AccessState = iota
	AccessPermissionNeeded
	AccessSelectionNeeded
	AccessPairingNeeded
	AccessPoweredOff
	AccessDenied
	AccessUnsupported
	AccessRequiresOperation
	AccessUnknown
	AccessCancelled
	AccessTimeout
	AccessMissingConfiguration
	AccessUnavailable
)

type AccessRequest struct {
	Operation AccessOperation
	Transport Transport
	Endpoint  Endpoint
	pairing   *PairingOptions
}

func DiscoverAccessRequest(transport Transport) AccessRequest {
	return AccessRequest{Operation: AccessDiscover, Transport: transport}
}

// LocalNetworkAccessRequest checks or requests host access without a device target.
func LocalNetworkAccessRequest() AccessRequest {
	return AccessRequest{Operation: AccessLocalNetwork}
}

func OpenAccessRequest(endpoint Endpoint) AccessRequest {
	return AccessRequest{Operation: AccessOpen, Endpoint: endpoint}
}

func SelectAccessRequest(template Endpoint) AccessRequest {
	return AccessRequest{Operation: AccessSelect, Endpoint: template}
}

func PairAccessRequest(endpoint classic.Endpoint) AccessRequest {
	return AccessRequest{Operation: AccessPair, Endpoint: endpoint}
}

type AccessResult struct {
	Message    string
	Status     AccessState
	Endpoint   Endpoint
	descriptor *os.File
}

// Close releases any descriptor owned by the prepared endpoint. Keep the
// result alive until an open using that endpoint has returned.
func (r AccessResult) Close() error {
	if r.descriptor == nil {
		return nil
	}
	err := r.descriptor.Close()
	if errors.Is(err, os.ErrClosed) {
		return nil
	}
	return err
}

// AccessStatus reads readiness without prompting, selecting or pairing.
func AccessStatus(ctx context.Context, request AccessRequest) (AccessResult, error) {
	return evaluateAccess(ctx, request, false)
}

// RequestAccess permits host interaction for this specific request.
func RequestAccess(ctx context.Context, request AccessRequest) (AccessResult, error) {
	return evaluateAccess(ctx, request, true)
}

func accessContextState(ctx context.Context) AccessState {
	switch ctx.Err() {
	case context.Canceled:
		return AccessCancelled
	case context.DeadlineExceeded:
		return AccessTimeout
	default:
		return AccessReady
	}
}

func evaluateAccess(ctx context.Context, request AccessRequest, interactive bool) (AccessResult, error) {
	if state := accessContextState(ctx); state != AccessReady {
		return AccessResult{Status: state}, nil
	}
	if request.Operation == AccessDiscover || request.Operation == AccessLocalNetwork {
		if request.Endpoint != nil {
			return AccessResult{}, ErrInvalidArg
		}
	} else {
		ep, err := endpointValue(request.Endpoint)
		if err != nil {
			return AccessResult{}, err
		}
		if value, ok := ep.(classic.Endpoint); ok {
			ep = model.ClassicOptions(value)
		}
		request.Endpoint = ep
	}
	outcome, err := accessOutcome(ctx, request, interactive)
	if target, ok := outcome.Endpoint.(model.ClassicOptions); ok {
		outcome.Endpoint = classic.Endpoint(target)
	}
	result := AccessResult{Status: AccessState(outcome.State), Message: outcome.Message, Endpoint: outcome.Endpoint, descriptor: outcome.Descriptor}
	if state := accessContextState(ctx); state != AccessReady {
		_ = result.Close()
		return AccessResult{Status: state}, nil
	}
	if err != nil {
		_ = result.Close()
		return AccessResult{}, err
	}
	return result, nil
}

func accessOutcome(ctx context.Context, request AccessRequest, interactive bool) (ffi.AccessOutcome, error) {
	if interactive && request.pairing != nil && request.pairing.Handler != nil {
		return evaluatePairing(ctx, request)
	}
	var retry *ffi.Retry
	if deadline, ok := ctx.Deadline(); ok {
		ms := milliseconds(time.Until(deadline))
		if ms == 0 {
			return ffi.AccessOutcome{State: int32(AccessTimeout)}, nil
		}
		retry = &ffi.Retry{MaxAttempts: 1, TimeoutMS: ms}
	}
	control, err := ffi.NewOpenControl(ctx, retry)
	if err != nil {
		return ffi.AccessOutcome{}, err
	}
	defer control.Free()
	return ffi.EvaluateAccess(int32(request.Operation), request.Transport, request.Endpoint, control, nil, interactive)
}
