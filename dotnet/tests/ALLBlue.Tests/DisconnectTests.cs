using System.Net;
using System.Net.Sockets;
using AllBlue.Endpoints;
using Xunit;

namespace AllBlue.Tests;

public class DisconnectTests
{
    [Fact]
    public void DriverCauseSurvivesLaterEventsAndClose()
    {
        using var driver = new Loopback();
        driver.Disconnect(DisconnectKind.DeviceRemoved);
        driver.Disconnect(DisconnectKind.Unknown);
        driver.Channel.Close();
        Assert.Equal(DisconnectKind.DeviceRemoved, driver.Channel.DisconnectReason?.Kind);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task FirstCauseIsVisibleAtTerminalEventAndAfterDispose(bool local)
    {
        using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(5));
        using var server = new TcpListener(IPAddress.Loopback, 0);
        server.Start();
        await using var channel = await ALLBlue.OpenAsync(new TcpEndpoint("127.0.0.1",
            checked((ushort)((IPEndPoint)server.LocalEndpoint).Port)));
        using var peer = await server.AcceptTcpClientAsync(limit.Token);
        Assert.Null(channel.DisconnectReason);
        await using var states = channel.WatchStateAsync(limit.Token).GetAsyncEnumerator();
        var pending = states.MoveNextAsync();
        if (local) channel.Close(); else peer.Close();
        while (await pending && states.Current != ConnectionState.Disconnected)
            pending = states.MoveNextAsync();
        Assert.Equal(ConnectionState.Disconnected, states.Current);
        Assert.Equal(ConnectionState.Disconnected, channel.State);
        var reason = channel.DisconnectReason;
        Assert.Equal(local ? DisconnectKind.LocalClose : DisconnectKind.PeerClosed, reason?.Kind);
        Assert.False(await states.MoveNextAsync());
        channel.Close();
        Assert.Equal(reason, channel.DisconnectReason);
    }
}
