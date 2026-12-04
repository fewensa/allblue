package allblue

import "github.com/fewensa/allblue/go/internal/model"

type OpenRetry = model.OpenRetry

// OpenOptions applies to one call to Open.
type OpenOptions struct {
	Interactive bool
	Retry       *OpenRetry
}
