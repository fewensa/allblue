namespace AllBlue.Endpoints;

public sealed record TcpEndpoint(string Host, ushort Port, NetworkBinding? Bind = null) : Endpoint
{
    public WifiHotspotConfig? Wifi { get; init; }
    public TimeSpan ConnectTimeout { get; init; } = TimeSpan.FromSeconds(5);
    public bool NoDelay { get; init; } = true;
    public TcpKeepalive? Keepalive { get; init; } = new();
    public nuint ReceiveBufferSize { get; init; }
    public nuint ReadBufferCapacity { get => RingCapacity; init => RingCapacity = value; }
    public OverflowPolicy OverflowPolicy { get; init; }
    public nuint SendBufferSize { get; init; }
}

public sealed record UdpEndpoint(string RemoteHost, ushort RemotePort, NetworkBinding? Bind = null,
    ushort LocalPort = 0, bool Broadcast = false, string? MulticastGroup = null,
    ushort MaxDatagramSize = 1472) : Endpoint
{
    public WifiHotspotConfig? Wifi { get; init; }
}
