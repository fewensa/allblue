package model

import (
	"math"
	"time"
)

// OpenRetry bounds preparation, opening attempts and waits by one total timeout.
type OpenRetry struct {
	MaxAttempts int
	Delay       time.Duration
	Timeout     time.Duration
}

func (r OpenRetry) Validate() error {
	const longest = math.MaxUint32 * time.Millisecond
	if r.MaxAttempts < 1 || uint64(r.MaxAttempts) > math.MaxUint32 ||
		r.Delay < 0 || r.Delay > longest || r.Timeout <= 0 || r.Timeout > longest {
		return ErrInvalidArg
	}
	return nil
}
