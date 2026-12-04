package net

import (
	"context"
	"github.com/fewensa/allblue/go/internal/ffi"
)

// ProcessNetworkTarget selects one existing network or a Wi-Fi association.
type ProcessNetworkTarget struct {
	Binding     *NetworkBinding
	Wifi        *WifiHotspotConfig
	Interactive bool
}

type ProcessNetworkLease = ffi.ProcessNetworkLease

// AcquireProcessNetwork selects the default for new unbound sockets and OS DNS.
// The context controls acquisition; the caller explicitly closes the returned lease.
func AcquireProcessNetwork(ctx context.Context, target ProcessNetworkTarget) (*ProcessNetworkLease, error) {
	return ffi.AcquireProcessNetwork(ctx, target.Binding, target.Wifi, target.Interactive)
}
