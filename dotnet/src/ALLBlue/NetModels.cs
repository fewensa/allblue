namespace AllBlue;

public sealed record ClassicDiscoveryOptions(bool IncludeCached = true);
public enum WifiBand : byte { Unknown, Band2Ghz, Band5Ghz, Band6Ghz }
public enum NetProtocol { Tcp, Udp }
public sealed record NetworkBinding(string? InterfaceName = null, uint InterfaceIndex = 0,
    string? LocalIp = null, ulong NetworkHandle = 0);
public enum NetInterfaceKind { Unknown, Wifi, Ethernet, Cellular, Loopback, Tunnel }
public sealed record NetInterface(NetworkBinding Binding, byte PrefixLength, NetInterfaceKind Kind);
public sealed record TcpKeepalive(uint IdleSeconds = 10, uint IntervalSeconds = 3, uint Retries = 3);
public sealed record NetDetail(string Host, ushort Port, NetProtocol Protocol, NetworkBinding Binding,
    string? Hostname, string? ServiceType, IReadOnlyList<(string Key, byte[] Value)> TxtRecords,
    byte[] RawProbeResponse) : DeviceDetail
{
    public string? ServiceInstanceName { get; init; }
}

public enum UdpProbeTarget { SubnetBroadcast, GlobalBroadcast, Multicast, Unicast, DirectedBroadcast, HostSweep }
public sealed record UdpProbeSpec(ushort Port, ReadOnlyMemory<byte> Payload, UdpProbeTarget Target,
    TimeSpan Interval, string? Host = null, ushort ResponsePort = 0)
{
    public ushort LocalPort { get => ResponsePort; init => ResponsePort = value; }
    public TimeSpan StartAfter { get; init; }
    public ushort MaxHosts { get; init; }
}
public sealed record NetDiscoveryOptions
{
    public NetworkBinding? Bind { get; init; }
    public IReadOnlyList<UdpProbeSpec> UdpProbes { get; init; } = [];
    public IReadOnlyList<string> MdnsServiceTypes { get; init; } = [];
    public IReadOnlyList<(string Host, ushort Port)> TcpCandidates { get; init; } = [];
    public bool DeduplicateResponses { get; init; } = true;
    public bool StopUdpOnFirstMatch { get; init; }
    public bool Interactive { get; init; }
    public Func<ALLBlueDevice, bool>? Filter { get; init; }
    public string? MdnsDestination { get; init; }
}

public enum WifiSecurity { Open, Wpa2Personal, Wpa3Personal, Unsupported = 3 }
public enum SsidMatch { Exact, Prefix }
public sealed record WifiAccessPoint(string Ssid, WifiSecurity Security)
{
    public string? Bssid { get; init; }
    public short? RssiDbm { get; init; }
    public uint? FrequencyMhz { get; init; }
    public ulong? SeenTimestampMs { get; init; }
    public WifiBand Band { get; init; }
}
public sealed record WifiHotspotInfo(string Ssid, byte PrefixLength, string? GatewayIp, NetworkBinding Binding)
{
    public string? Bssid { get; init; }
    public short? RssiDbm { get; init; }
    public uint? FrequencyMhz { get; init; }
    public ulong? SeenTimestampMs { get; init; }
    public WifiBand Band { get; init; }
}
public sealed record WifiHotspotConfig(string Ssid, SsidMatch Match = SsidMatch.Exact,
    string? Passphrase = null, WifiSecurity Security = WifiSecurity.Open, bool JoinOnce = true,
    TimeSpan Timeout = default);
