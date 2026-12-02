namespace AllBlue;

public enum NetProtocol { Tcp, Udp }
public sealed record NetworkBinding(string? InterfaceName = null, uint InterfaceIndex = 0,
    string? LocalIp = null, ulong NetworkHandle = 0);
public sealed record TcpKeepalive(uint IdleSeconds = 10, uint IntervalSeconds = 3, uint Retries = 3);
public sealed record NetDetail(string Host, ushort Port, NetProtocol Protocol, NetworkBinding Binding,
    string? Hostname, string? ServiceType, IReadOnlyList<(string Key, byte[] Value)> TxtRecords,
    byte[] RawProbeResponse) : DeviceDetail;

public enum UdpProbeTarget { SubnetBroadcast, GlobalBroadcast, Multicast, Unicast }
public sealed record UdpProbeSpec(ushort Port, ReadOnlyMemory<byte> Payload, UdpProbeTarget Target,
    TimeSpan Interval, string? Host = null, ushort ResponsePort = 0);
public sealed record NetDiscoveryOptions
{
    public NetworkBinding? Bind { get; init; }
    public IReadOnlyList<UdpProbeSpec> UdpProbes { get; init; } = [];
    public IReadOnlyList<string> MdnsServiceTypes { get; init; } = [];
    public IReadOnlyList<(string Host, ushort Port)> TcpCandidates { get; init; } = [];
    public string? MdnsDestination { get; init; }
}

public enum WifiSecurity { Open, Wpa2Personal, Wpa3Personal }
public enum SsidMatch { Exact, Prefix }
public sealed record WifiAccessPoint(string Ssid, WifiSecurity Security);
public sealed record WifiHotspotInfo(string Ssid, byte PrefixLength, string? GatewayIp, NetworkBinding Binding);
public sealed record WifiHotspotConfig(string Ssid, SsidMatch Match = SsidMatch.Exact,
    string? Passphrase = null, WifiSecurity Security = WifiSecurity.Open, bool JoinOnce = true,
    TimeSpan Timeout = default);
