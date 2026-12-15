// Package net opens TCP and UDP channels and discovers devices on a LAN.
package net

import (
	"context"

	"github.com/fewensa/allblue/go"
	"github.com/fewensa/allblue/go/internal/ffi"
	"github.com/fewensa/allblue/go/internal/model"
)

type NetProtocol = allblue.NetProtocol
type NetworkBinding = allblue.NetworkBinding
type NetInterface = model.NetInterface
type InterfaceKind = model.InterfaceKind
type TcpKeepalive = allblue.TcpKeepalive
type TcpEndpoint = allblue.TcpEndpoint
type UdpEndpoint = allblue.UdpEndpoint
type TxtRecord = allblue.TxtRecord
type NetInfo = allblue.NetInfo
type NetDetail = allblue.NetDetail
type UdpProbeTarget = allblue.UdpProbeTarget
type UdpProbeSpec = allblue.UdpProbeSpec
type TcpCandidate = allblue.TcpCandidate
type NetDiscoveryOptions = allblue.NetDiscoveryOptions
type WifiBand = allblue.WifiBand
type WifiRadio = allblue.WifiRadio
type OverflowPolicy = allblue.OverflowPolicy
type WifiSecurity = allblue.WifiSecurity
type SsidMatch = allblue.SsidMatch
type WifiAccessPoint = allblue.WifiAccessPoint
type WifiHotspotConfig = allblue.WifiHotspotConfig
type WifiHotspotInfo = allblue.WifiHotspotInfo
type WifiHotspot = allblue.WifiHotspot
type WifiHotspotSession = allblue.WifiHotspotSession
type WifiHotspotState = allblue.WifiHotspotState

const (
	WifiHotspotConnected = allblue.WifiHotspotConnected
	WifiHotspotUnknown   = allblue.WifiHotspotUnknown
	WifiHotspotLost      = allblue.WifiHotspotLost
)

const (
	InterfaceUnknown        = model.InterfaceUnknown
	InterfaceWifi           = model.InterfaceWifi
	InterfaceEthernet       = model.InterfaceEthernet
	InterfaceCellular       = model.InterfaceCellular
	InterfaceLoopback       = model.InterfaceLoopback
	InterfaceTunnel         = model.InterfaceTunnel
	DirectedBroadcast       = model.DirectedBroadcast
	HostSweep               = model.HostSweep
	BandUnknown             = allblue.BandUnknown
	Band2GHz                = allblue.Band2GHz
	Band5GHz                = allblue.Band5GHz
	Band6GHz                = allblue.Band6GHz
	OverflowBlock           = allblue.OverflowBlock
	OverflowDropOldest      = allblue.OverflowDropOldest
	OverflowDropNewest      = allblue.OverflowDropNewest
	TCP                     = allblue.TCP
	UDP                     = allblue.UDP
	SubnetBroadcast         = allblue.SubnetBroadcast
	GlobalBroadcast         = allblue.GlobalBroadcast
	Multicast               = allblue.Multicast
	Unicast                 = allblue.Unicast
	WifiOpen                = allblue.WifiOpen
	Wpa2Personal            = allblue.Wpa2Personal
	Wpa3Personal            = allblue.Wpa3Personal
	WifiSecurityUnsupported = allblue.WifiSecurityUnsupported
	Exact                   = allblue.Exact
	Prefix                  = allblue.Prefix
)

func OpenTCP(ctx context.Context, endpoint TcpEndpoint) (*allblue.Channel, error) {
	return allblue.Open(ctx, endpoint)
}

func OpenTCPWithOptions(ctx context.Context, endpoint TcpEndpoint, options allblue.OpenOptions) (*allblue.Channel, error) {
	return allblue.OpenWithOptions(ctx, endpoint, options)
}
func OpenUDP(ctx context.Context, endpoint UdpEndpoint) (*allblue.Channel, error) {
	return allblue.Open(ctx, endpoint)
}

func OpenUDPWithOptions(ctx context.Context, endpoint UdpEndpoint, options allblue.OpenOptions) (*allblue.Channel, error) {
	return allblue.OpenWithOptions(ctx, endpoint, options)
}

// Interfaces returns one row per active IPv4 address, including loopback.
func Interfaces(ctx context.Context) ([]NetInterface, error) {
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	return ffi.NetInterfaces()
}

func Discover(ctx context.Context, options NetDiscoveryOptions) (<-chan allblue.ALLBlueDevice, error) {
	return allblue.DiscoverNet(ctx, options)
}

func DiscoverWithOptions(ctx context.Context, options NetDiscoveryOptions, access allblue.DiscoverOptions) (<-chan allblue.ALLBlueDevice, error) {
	return allblue.DiscoverNetWithOptions(ctx, options, access)
}

func WifiBandFromFrequencyMHz(mhz uint32) WifiBand { return allblue.WifiBandFromFrequencyMHz(mhz) }
