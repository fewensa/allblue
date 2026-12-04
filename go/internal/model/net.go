package model

type NetProtocol int32

const (
	TCP NetProtocol = iota
	UDP
)

type NetworkBinding struct {
	InterfaceName  string
	InterfaceIndex uint32
	LocalIP        string
	NetworkHandle  uint64
}

type TcpKeepalive struct{ IdleSeconds, IntervalSeconds, Retries uint32 }

// NetInfo describes observed TCP endpoints. Empty IP and zero port mean unavailable.
type NetInfo struct {
	LocalIP, RemoteIP           string
	LocalPort, RemotePort       uint16
	LocalScopeID, RemoteScopeID uint32
}

type TcpEndpoint struct {
	WiFi                           *WifiHotspotConfig
	Host                           string
	Port                           uint16
	Bind                           NetworkBinding
	ConnectTimeoutMS               uint32
	EnableNagle, DisableKeepalive  bool
	Keepalive                      TcpKeepalive
	ReadBufferCapacity             uint
	OverflowPolicy                 OverflowPolicy
	RecvBufferSize, SendBufferSize uint
}

func (TcpEndpoint) EndpointKind() Transport { return Net }

type UdpEndpoint struct {
	WiFi                                   *WifiHotspotConfig
	RemoteHost                             string
	RemotePort, LocalPort, MaxDatagramSize uint16
	Bind                                   NetworkBinding
	Broadcast                              bool
	MulticastGroup                         string
}

func (UdpEndpoint) EndpointKind() Transport { return Net }

type TxtRecord struct {
	Key   string
	Value []byte
}
type NetDetail struct {
	Host                                       string
	Port                                       uint16
	Protocol                                   NetProtocol
	Bind                                       NetworkBinding
	Hostname, ServiceType, ServiceInstanceName string
	TxtRecords                                 []TxtRecord
	RawProbeResponse                           []byte
}
type InterfaceKind int32

const (
	InterfaceUnknown InterfaceKind = iota
	InterfaceWifi
	InterfaceEthernet
	InterfaceCellular
	InterfaceLoopback
	InterfaceTunnel
)

type NetInterface struct {
	Bind      NetworkBinding
	PrefixLen uint8
	Kind      InterfaceKind
}

type UdpProbeTarget int32

const (
	SubnetBroadcast UdpProbeTarget = iota
	GlobalBroadcast
	Multicast
	Unicast
	DirectedBroadcast
	HostSweep
)

type UdpProbeSpec struct {
	Target                        UdpProbeTarget
	Host                          string
	Port, ResponsePort, LocalPort uint16
	StartAfterMS                  uint32
	MaxHosts                      uint16
	IntervalMS                    uint32
	Payload                       []byte
}
type TcpCandidate struct {
	Host string
	Port uint16
}
type NetDiscoveryOptions struct {
	StopUDPOnFirstMatch bool
	// Filter runs on the discovery goroutine before a UDP reply can stop fallback work.
	Filter func(NetDetail) bool
	// OnError receives an asynchronous backend failure, including observed Bonjour policy denial.
	OnError              func(error)
	DeduplicateResponses *bool
	Bind                 NetworkBinding
	UdpProbes            []UdpProbeSpec
	MdnsServiceTypes     []string
	MdnsDestination      string
	TcpCandidates        []TcpCandidate
}

type WifiSecurity int32

const (
	WifiOpen WifiSecurity = iota
	Wpa2Personal
	Wpa3Personal
	WifiSecurityUnsupported WifiSecurity = 3
)

type SsidMatch int

const (
	Exact SsidMatch = iota
	Prefix
)

type OverflowPolicy uint

const (
	OverflowDefault OverflowPolicy = iota
	OverflowBlock
	OverflowDropOldest
	OverflowDropNewest
)

type WifiBand uint8

const (
	BandUnknown WifiBand = iota
	Band2GHz
	Band5GHz
	Band6GHz
)

type WifiRadio struct {
	BSSID           string
	RSSIDBm         *int16
	FrequencyMHz    *uint32
	SeenTimestampMS *uint64
	Band            WifiBand
}

type WifiAccessPoint struct {
	WifiRadio
	SSID     string
	Security WifiSecurity
}
type WifiHotspotConfig struct {
	SSID, Passphrase string
	Match            SsidMatch
	Security         WifiSecurity
	Persistent       bool
	TimeoutMS        uint32
}
type WifiHotspotInfo struct {
	WifiRadio
	SSID, GatewayIP string
	PrefixLen       uint8
	Bind            NetworkBinding
}

func WifiBandFromFrequencyMHz(mhz uint32) WifiBand {
	switch {
	case mhz >= 2400 && mhz <= 2500:
		return Band2GHz
	case mhz >= 4900 && mhz <= 5900:
		return Band5GHz
	case mhz >= 5925 && mhz <= 7125:
		return Band6GHz
	default:
		return BandUnknown
	}
}
