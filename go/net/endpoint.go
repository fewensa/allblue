// Package net opens TCP and UDP channels and discovers devices on a LAN.
package net

import (
	"context"

	"github.com/fewensa/allblue/go"
)

type NetProtocol = allblue.NetProtocol
type NetworkBinding = allblue.NetworkBinding
type TcpKeepalive = allblue.TcpKeepalive
type TcpEndpoint = allblue.TcpEndpoint
type UdpEndpoint = allblue.UdpEndpoint
type TxtRecord = allblue.TxtRecord
type NetDetail = allblue.NetDetail
type UdpProbeTarget = allblue.UdpProbeTarget
type UdpProbeSpec = allblue.UdpProbeSpec
type TcpCandidate = allblue.TcpCandidate
type NetDiscoveryOptions = allblue.NetDiscoveryOptions
type WifiSecurity = allblue.WifiSecurity
type SsidMatch = allblue.SsidMatch
type WifiAccessPoint = allblue.WifiAccessPoint
type WifiHotspotConfig = allblue.WifiHotspotConfig
type WifiHotspotInfo = allblue.WifiHotspotInfo
type WifiHotspot = allblue.WifiHotspot
type WifiHotspotSession = allblue.WifiHotspotSession

const (
	TCP             = allblue.TCP
	UDP             = allblue.UDP
	SubnetBroadcast = allblue.SubnetBroadcast
	GlobalBroadcast = allblue.GlobalBroadcast
	Multicast       = allblue.Multicast
	Unicast         = allblue.Unicast
	WifiOpen        = allblue.WifiOpen
	Wpa2Personal    = allblue.Wpa2Personal
	Wpa3Personal    = allblue.Wpa3Personal
	Exact           = allblue.Exact
	Prefix          = allblue.Prefix
)

func OpenTCP(ctx context.Context, endpoint TcpEndpoint) (*allblue.Channel, error) {
	return allblue.Open(ctx, endpoint)
}
func OpenUDP(ctx context.Context, endpoint UdpEndpoint) (*allblue.Channel, error) {
	return allblue.Open(ctx, endpoint)
}
func Discover(ctx context.Context, options NetDiscoveryOptions) (<-chan allblue.ALLBlueDevice, error) {
	return allblue.DiscoverNet(ctx, options)
}
