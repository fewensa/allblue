using System.Net;
using System.Net.Sockets;
using AllBlue.Endpoints;
using Xunit;

namespace AllBlue.Tests;

[Collection(nameof(NativeDiscoveryCollection))]
public class NetTests
{
    [Fact]
    public void SupportedTransportsContainsConcreteTransports()
    {
        var available = ALLBlue.SupportedTransports;
        Assert.Contains(Transport.Net, available);
        Assert.DoesNotContain(Transport.All, available);
        Assert.Equal(available.Count > 0, ALLBlue.SupportsTransport(Transport.All));
        Assert.All(available, transport => Assert.True(ALLBlue.SupportsTransport(transport)));
    }

    private static readonly IPAddress Local = IPAddress.Parse("127.0.0.1");
    private static ushort Port(IPEndPoint endpoint) => checked((ushort)endpoint.Port);
    private static CancellationTokenSource Deadline() => new(TimeSpan.FromSeconds(5));

    private sealed class HotspotFixtureAttribute : FactAttribute
    {
        public HotspotFixtureAttribute()
        {
            if (Environment.GetEnvironmentVariable("ALLBLUE_HOTSPOT_TCP_PORT") is null)
                Skip = "requires scripts/test-hotspot-open.py";
        }
    }

    [HotspotFixture]
    public async Task SharedHotspot()
    {
        var wifi = new WifiHotspotConfig("Printer");
        var tcpPort = ushort.Parse(Environment.GetEnvironmentVariable("ALLBLUE_HOTSPOT_TCP_PORT")!);
        var udpPort = ushort.Parse(Environment.GetEnvironmentVariable("ALLBLUE_HOTSPOT_UDP_PORT")!);
        using var tcp = await ALLBlue.OpenAsync(new TcpEndpoint(Local.ToString(), tcpPort) { Wifi = wifi }, interactive: true);
        using var udp = await ALLBlue.OpenAsync(new UdpEndpoint(Local.ToString(), udpPort) { Wifi = wifi });
        tcp.Write([84]);
        tcp.Dispose();
        udp.Write([85]);
    }

    [Fact]
    public async Task HotspotAndBindingConflict()
    {
        var wifi = new WifiHotspotConfig("Printer");
        var bind = new NetworkBinding(LocalIp: Local.ToString());
        Endpoint[] endpoints = [new TcpEndpoint(Local.ToString(), 9100, bind) { Wifi = wifi },
            new UdpEndpoint(Local.ToString(), 9101, bind) { Wifi = wifi }];
        foreach (var endpoint in endpoints)
        {
            var error = await Assert.ThrowsAsync<Exceptions.ALLBlueException>(async () =>
            {
                using var channel = await ALLBlue.OpenAsync(endpoint);
            });
            Assert.Equal(Exceptions.ErrorCode.InvalidArgument, error.Code);
        }
    }

    [Fact]
    public async Task TaggedFlowFramesAreExcludedFromReads()
    {
        using var limit = Deadline();
        using var loop = new Loopback();
        await using var packets = loop.Channel.WatchPacketsAsync(limit.Token).GetAsyncEnumerator();
        var next = packets.MoveNextAsync();
        loop.Flow([1, 2]);
        loop.Channel.Write(new byte[] { 3, 4 });
        Assert.True(await next);
        Assert.Equal(PacketKind.FlowControl, packets.Current.Kind);
        Assert.Equal(new byte[] { 1, 2 }, packets.Current.Data.ToArray());
        Assert.True(await packets.MoveNextAsync());
        Assert.Equal(PacketKind.Data, packets.Current.Kind);
        Assert.Equal(new byte[] { 3, 4 }, loop.Channel.TryRead());
    }

    [Fact]
    public void BleWriteOverridesReachTheNativeUuidParser()
    {
        using var loop = new Loopback();
        foreach (bool response in new[] { true, false })
        {
            var ex = Assert.Throws<Exceptions.ALLBlueException>(() =>
                loop.Channel.Write(new byte[] { 1 }, response, "invalid-uuid"));
            Assert.Equal(Exceptions.ErrorCode.InvalidArgument, ex.Code);
        }
    }

    [Theory]
    [InlineData(SsidMatch.Exact, true, 0, 0)]
    [InlineData(SsidMatch.Prefix, true, 1, 0)]
    [InlineData(SsidMatch.Prefix, false, 1, 1)]
    public void NativeHotspotPreservesMatchAndOwnership(SsidMatch match, bool once, int prefix, int persistent)
    {
        using var scope = new Interop.OpenChannel();
        var options = scope.Hotspot(new("Printer", match, JoinOnce: once));
        Assert.Equal(prefix, (int)options.Prefix);
        Assert.Equal(persistent, (int)options.Persistent);
    }

    [Fact]
    public void CancelBeforeAssociation()
    {
        using var stop = new CancellationTokenSource();
        stop.Cancel();
        Assert.Throws<OperationCanceledException>(() => WifiHotspot.Connect(new("sample"), stop.Token));
    }

    [Fact]
    public void NativeCancellationPreservesCodeAndToken()
    {
        using var stop = new CancellationTokenSource();
        stop.Cancel();
        var error = Assert.Throws<Exceptions.ALLBlueOperationCanceledException>(() => Interop.Errors.Check(-11, stop.Token));
        Assert.Equal(Exceptions.ALLBlueErrorCode.Cancelled, error.Code);
        Assert.Equal(-11, (int)error.Code);
        Assert.Equal(stop.Token, error.CancellationToken);
        Assert.Throws<Exceptions.ALLBlueTimeoutException>(() => Interop.Errors.Check(-4, stop.Token));
        Assert.Equal(Exceptions.ErrorCode.Disconnected,
            Assert.Throws<Exceptions.ALLBlueException>(() => Interop.Errors.Check(-5, stop.Token)).Code);
    }

    [Fact]
    public void UnsupportedSecurityCannotJoin()
    {
        Assert.Equal(3, (int)WifiSecurity.Unsupported);
        var error = Assert.Throws<Exceptions.ALLBlueException>(() =>
            WifiHotspot.Connect(new("sample", Security: WifiSecurity.Unsupported)));
        Assert.Equal(Exceptions.ErrorCode.Unsupported, error.Code);
    }

    [Fact]
    public async Task TcpDuplex()
    {
        using var limit = Deadline();
        using var server = new TcpListener(Local, 0);
        server.Start();
        using var channel = ALLBlue.Open(new TcpEndpoint(Local.ToString(), Port((IPEndPoint)server.LocalEndpoint)));
        using var peer = await server.AcceptTcpClientAsync(limit.Token);
        var observed = new NetInfo(Local.ToString(), Port((IPEndPoint)peer.Client.RemoteEndPoint!),
            Local.ToString(), Port((IPEndPoint)server.LocalEndpoint), null, null);
        Assert.Equal(observed, channel.NetInfo);
        byte[] data = [1, 2, 0, 3];
        channel.Write(data);
        var received = new byte[data.Length];
        await peer.GetStream().ReadExactlyAsync(received, limit.Token);
        Assert.Equal(data, received);
        await peer.GetStream().WriteAsync(received, limit.Token);
        Assert.Equal(data, await channel.ReadExactAsync(data.Length, TimeSpan.FromSeconds(3), limit.Token));
        channel.Dispose();
        Assert.Equal(observed, channel.NetInfo);
    }

    [Fact]
    public async Task UdpDatagrams()
    {
        using var limit = Deadline();
        using var server = new UdpClient(new IPEndPoint(Local, 0));
        using var channel = ALLBlue.Open(new UdpEndpoint(Local.ToString(), Port((IPEndPoint)server.Client.LocalEndPoint!)));
        await using var packets = channel.WatchPacketsAsync(limit.Token).GetAsyncEnumerator();
        var next = packets.MoveNextAsync();
        foreach (byte[] bytes in new byte[][] { [1, 2, 3], [4, 0] })
        {
            channel.Write(bytes);
            var received = await server.ReceiveAsync(limit.Token);
            Assert.Equal(bytes, received.Buffer);
            await server.SendAsync(bytes, received.RemoteEndPoint, limit.Token);
            Assert.True(await next);
            Assert.Equal(bytes, packets.Current.Data.ToArray());
            Assert.Equal(PacketKind.Data, packets.Current.Kind);
            Assert.Equal(Local.ToString(), packets.Current.RemoteIp);
            Assert.Equal(Port((IPEndPoint)server.Client.LocalEndPoint!), packets.Current.RemotePort);
            Assert.Equal(server.Client.LocalEndPoint!.ToString(), packets.Current.Source);
            if (bytes.Length == 3) next = packets.MoveNextAsync();
        }
    }

    [Fact]
    public async Task TcpCandidate()
    {
        using var limit = Deadline();
        using var server = new TcpListener(Local, 0);
        server.Start();
        ushort port = Port((IPEndPoint)server.LocalEndpoint);
        var options = new NetDiscoveryOptions { Bind = new(LocalIp: Local.ToString()), TcpCandidates = [(Local.ToString(), port)] };
        await using var states = ALLBlue.WatchDiscoveryStateAsync(Transport.Net, limit.Token).GetAsyncEnumerator();
        Assert.True(await states.MoveNextAsync());
        Assert.False(states.Current);
        Assert.False(ALLBlue.IsDiscovering(Transport.Net));
        await using var scan = ALLBlue.DiscoverAsync(options, limit.Token).GetAsyncEnumerator();
        Assert.True(await scan.MoveNextAsync());
        Assert.True(await states.MoveNextAsync());
        Assert.True(states.Current);
        Assert.True(await states.MoveNextAsync());
        Assert.False(states.Current);
        var endpoint = Assert.IsType<TcpEndpoint>(scan.Current.ToEndpoint());
        Assert.Equal(port, endpoint.Port);
        Assert.Equal(Local.ToString(), endpoint.Host);
        Assert.False(await scan.MoveNextAsync());
        var waiting = states.MoveNextAsync().AsTask();
        limit.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => waiting);
    }

    [Fact]
    public async Task UdpProbe()
    {
        using var limit = Deadline();
        using var server = new UdpClient(new IPEndPoint(Local, 0));
        ushort port = Port((IPEndPoint)server.Client.LocalEndPoint!);
        byte[] query = [0, 3], response = [3, 0, 1];
        var options = new NetDiscoveryOptions { Bind = new(LocalIp: Local.ToString()), UdpProbes = [new(port, query, UdpProbeTarget.Unicast, TimeSpan.FromSeconds(1), Local.ToString())] };
        await using (var scan = ALLBlue.DiscoverAsync(options, limit.Token).GetAsyncEnumerator())
        {
            var next = scan.MoveNextAsync().AsTask();
            await Task.WhenAll(next, Reply());
            Assert.True(await next);
            Assert.Equal(response, Assert.IsType<NetDetail>(scan.Current.Detail).RawProbeResponse);
            Assert.Equal(port, Assert.IsType<UdpEndpoint>(scan.Current.ToEndpoint()).RemotePort);
        }
        Assert.False(ALLBlue.IsDiscovering(Transport.Net));

        async Task Reply()
        {
            var received = await server.ReceiveAsync(limit.Token);
            Assert.Equal(query, received.Buffer);
            await server.SendAsync(response, received.RemoteEndPoint, limit.Token);
        }
    }
}
