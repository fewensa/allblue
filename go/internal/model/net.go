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
type TcpEndpoint struct {
	Host                           string
	Port                           uint16
	Bind                           NetworkBinding
	ConnectTimeoutMS               uint32
	EnableNagle, DisableKeepalive  bool
	Keepalive                      TcpKeepalive
	RecvBufferSize, SendBufferSize uint
}

func (TcpEndpoint) EndpointKind() Transport { return Net }

type UdpEndpoint struct {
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
	Host                  string
	Port                  uint16
	Protocol              NetProtocol
	Bind                  NetworkBinding
	Hostname, ServiceType string
	TxtRecords            []TxtRecord
	RawProbeResponse      []byte
}
type UdpProbeTarget int32

const (
	SubnetBroadcast UdpProbeTarget = iota
	GlobalBroadcast
	Multicast
	Unicast
)

type UdpProbeSpec struct {
	Target             UdpProbeTarget
	Host               string
	Port, ResponsePort uint16
	IntervalMS         uint32
	Payload            []byte
}
type TcpCandidate struct {
	Host string
	Port uint16
}
type NetDiscoveryOptions struct {
	Bind             NetworkBinding
	UdpProbes        []UdpProbeSpec
	MdnsServiceTypes []string
	MdnsDestination  string
	TcpCandidates    []TcpCandidate
}

type WifiSecurity int32

const (
	WifiOpen WifiSecurity = iota
	Wpa2Personal
	Wpa3Personal
)

type SsidMatch int

const (
	Exact SsidMatch = iota
	Prefix
)

type WifiAccessPoint struct {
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
	SSID, GatewayIP string
	PrefixLen       uint8
	Bind            NetworkBinding
}
