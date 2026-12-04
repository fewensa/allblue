package allblue

import (
	"context"
	"time"

	"github.com/fewensa/allblue/go/classic"
	"github.com/fewensa/allblue/go/internal/ffi"
)

type AccessOperation int32

const (
	AccessDiscover AccessOperation = iota + 1
	AccessOpen
	AccessSelect
	AccessPair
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
}

func DiscoverAccessRequest(transport Transport) AccessRequest {
	return AccessRequest{Operation: AccessDiscover, Transport: transport}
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
	Status   AccessState
	Endpoint Endpoint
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
	if request.Operation == AccessDiscover {
		if request.Endpoint != nil {
			return AccessResult{}, ErrInvalidArg
		}
	} else {
		ep, err := endpointValue(request.Endpoint)
		if err != nil {
			return AccessResult{}, err
		}
		request.Endpoint = ep
	}
	var retry *ffi.Retry
	if deadline, ok := ctx.Deadline(); ok {
		ms := milliseconds(time.Until(deadline))
		if ms == 0 {
			return AccessResult{Status: AccessTimeout}, nil
		}
		retry = &ffi.Retry{MaxAttempts: 1, TimeoutMS: ms}
	}
	control, err := ffi.NewOpenControl(ctx, retry)
	if err != nil {
		return AccessResult{}, err
	}
	defer control.Free()
	state, target, err := ffi.EvaluateAccess(int32(request.Operation), request.Transport, request.Endpoint, control, interactive)
	if state := accessContextState(ctx); state != AccessReady {
		return AccessResult{Status: state}, nil
	}
	return AccessResult{Status: AccessState(state), Endpoint: target}, err
}
