using System.Net;
using System.Net.Sockets;
using Xunit;

namespace AllBlue.Tests;

[Collection(nameof(NativeDiscoveryCollection))]
public class NetDiscoveryTests
{
    [Fact]
    public async Task StopsDelayedProbesAfterAnAcceptedReply()
    {
        var link = Assert.Single(await ALLBlueNet.InterfacesAsync(), row => row.Binding.LocalIp == "127.0.0.1");
        Assert.Equal(NetInterfaceKind.Loopback, link.Kind);
        Assert.InRange(link.PrefixLength, 1, 32);
        using var first = new UdpClient(new IPEndPoint(IPAddress.Loopback, 0));
        using var second = new UdpClient(new IPEndPoint(IPAddress.Loopback, 0));
        using var late = new UdpClient(new IPEndPoint(IPAddress.Loopback, 0));
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(4));
        var options = new NetDiscoveryOptions {
            Bind = link.Binding, StopUdpOnFirstMatch = true, Interactive = true,
            Filter = device => device.Detail is NetDetail d && d.RawProbeResponse.AsSpan().SequenceEqual("valid"u8),
            UdpProbes = [Probe(first, 0), Probe(second, 100), Probe(late, 800)],
        };
        await using var scan = ALLBlue.DiscoverAsync(options, deadline.Token).GetAsyncEnumerator();
        var next = scan.MoveNextAsync().AsTask();
        await Task.WhenAll(next, ReplyToProbes());
        Assert.True(await next);
        Assert.Equal(Port(second), Assert.IsType<NetDetail>(scan.Current.Detail).Port);
        Assert.False(await scan.MoveNextAsync());
        await Task.Delay(850, deadline.Token);
        Assert.Equal(0, late.Available);

        async Task ReplyToProbes()
        {
            await Reply(first, "wrong"u8.ToArray(), deadline.Token);
            await Reply(second, "valid"u8.ToArray(), deadline.Token);
        }
    }

    private static UdpProbeSpec Probe(UdpClient peer, int delay) =>
        new(Port(peer), "query"u8.ToArray(), UdpProbeTarget.HostSweep, TimeSpan.FromMilliseconds(100), "127.0.0.1/32")
        { MaxHosts = 1, StartAfter = TimeSpan.FromMilliseconds(delay) };

    private static ushort Port(UdpClient peer) => (ushort)((IPEndPoint)peer.Client.LocalEndPoint!).Port;

    private static async Task Reply(UdpClient peer, byte[] payload, CancellationToken token)
    {
        var request = await peer.ReceiveAsync(token);
        Assert.Equal("query"u8.ToArray(), request.Buffer);
        await peer.SendAsync(payload, request.RemoteEndPoint, token);
    }
}
