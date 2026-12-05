package allblue

import (
	"context"
	"github.com/fewensa/allblue/go/internal/ffi"
	"github.com/fewensa/allblue/go/internal/lifetime"
	"github.com/fewensa/allblue/go/internal/model"
)

type NetInterface = model.NetInterface
type InterfaceKind = model.InterfaceKind
type NetProtocol = model.NetProtocol
type NetworkBinding = model.NetworkBinding
type TcpKeepalive = model.TcpKeepalive
type TcpEndpoint = model.TcpEndpoint
type UdpEndpoint = model.UdpEndpoint
type TxtRecord = model.TxtRecord
type NetInfo = model.NetInfo
type NetDetail = model.NetDetail
type UdpProbeTarget = model.UdpProbeTarget
type UdpProbeSpec = model.UdpProbeSpec
type TcpCandidate = model.TcpCandidate
type NetDiscoveryOptions = model.NetDiscoveryOptions
type WifiBand = model.WifiBand
type WifiRadio = model.WifiRadio
type OverflowPolicy = model.OverflowPolicy

const (
	BandUnknown        = model.BandUnknown
	Band2GHz           = model.Band2GHz
	Band5GHz           = model.Band5GHz
	Band6GHz           = model.Band6GHz
	OverflowDefault    = model.OverflowDefault
	OverflowBlock      = model.OverflowBlock
	OverflowDropOldest = model.OverflowDropOldest
	OverflowDropNewest = model.OverflowDropNewest
)

type WifiSecurity = model.WifiSecurity
type SsidMatch = model.SsidMatch
type WifiAccessPoint = model.WifiAccessPoint
type WifiHotspotConfig = model.WifiHotspotConfig
type WifiHotspotInfo = model.WifiHotspotInfo
type WifiHotspotSession = ffi.WifiHotspotSession
type WifiHotspotState = ffi.WifiHotspotState

const (
	WifiHotspotConnected = ffi.WifiHotspotConnected
	WifiHotspotUnknown   = ffi.WifiHotspotUnknown
	WifiHotspotLost      = ffi.WifiHotspotLost
)

const (
	TCP                     = model.TCP
	UDP                     = model.UDP
	SubnetBroadcast         = model.SubnetBroadcast
	GlobalBroadcast         = model.GlobalBroadcast
	Multicast               = model.Multicast
	Unicast                 = model.Unicast
	DirectedBroadcast       = model.DirectedBroadcast
	HostSweep               = model.HostSweep
	WifiOpen                = model.WifiOpen
	Wpa2Personal            = model.Wpa2Personal
	Wpa3Personal            = model.Wpa3Personal
	WifiSecurityUnsupported = model.WifiSecurityUnsupported
	Exact                   = model.Exact
	Prefix                  = model.Prefix
)

func DiscoverNet(ctx context.Context, opts NetDiscoveryOptions) (<-chan ALLBlueDevice, error) {
	return DiscoverNetWithOptions(ctx, opts, DiscoverOptions{})
}

func DiscoverNetWithOptions(ctx context.Context, opts NetDiscoveryOptions, access DiscoverOptions) (<-chan ALLBlueDevice, error) {
	var acknowledge func()
	matched := false
	accept := func(d ALLBlueDevice) bool {
		if opts.Filter == nil {
			return true
		}
		if d.Net == nil || !opts.Filter(*d.Net) {
			return false
		}
		if opts.StopUDPOnFirstMatch && d.Net.Protocol == UDP && d.Net.ServiceType == "" {
			if matched {
				return false
			}
			acknowledge()
			matched = true
		}
		return true
	}
	return lifetime.DiscoverUntil(ctx, accept, func(emit func(ALLBlueDevice), done func()) (func(), error) {
		ack, stop, err := ffi.DiscoverNet(opts, access.Interactive, func(d ffi.Device) { emit(ALLBlueDevice(d)) }, done)
		acknowledge = ack
		return stop, err
	})
}

// NetInfo returns the connected TCP snapshot while the channel handle is live.
func (c *Channel) NetInfo() (*NetInfo, error) {
	if !c.owner.Start() {
		return nil, ErrDisconnected
	}
	defer c.owner.End()
	return c.raw.NetInfo()
}

type WifiHotspot struct{}

func (WifiHotspot) ScanAccessPoints(timeoutMS uint32) ([]WifiAccessPoint, error) {
	return ffi.WifiScan(timeoutMS)
}
func (WifiHotspot) CurrentNetwork() (*WifiHotspotInfo, error) { return ffi.WifiCurrent() }
func (WifiHotspot) Connect(opts WifiHotspotConfig) (*WifiHotspotSession, error) {
	return ffi.WifiConnect(context.Background(), opts)
}

// ConnectContext aborts a pending association when ctx is cancelled.
func (WifiHotspot) ConnectContext(ctx context.Context, opts WifiHotspotConfig) (*WifiHotspotSession, error) {
	return ffi.WifiConnect(ctx, opts)
}

// ConnectHotspot joins a network until ctx ends.
func ConnectHotspot(ctx context.Context, opts WifiHotspotConfig) (*WifiHotspotSession, error) {
	return ffi.WifiConnect(ctx, opts)
}

func WifiBandFromFrequencyMHz(mhz uint32) WifiBand { return model.WifiBandFromFrequencyMHz(mhz) }
