using System.Net;
using System.Net.Sockets;
using AllBlue.Endpoints;
using AllBlue.Exceptions;
using Xunit;

namespace AllBlue.Tests;

public class OpenRetryTests
{
    [Fact]
    public async Task RefusedConnectionCanOpenOnceTheServerListens()
    {
        using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(5));
        using var listener = new Socket(SocketType.Stream, ProtocolType.Tcp);
        listener.Bind(new IPEndPoint(IPAddress.Loopback, 0));
        var port = checked((ushort)((IPEndPoint)listener.LocalEndPoint!).Port);
        var endpoint = new TcpEndpoint("127.0.0.1", port);
        var retry = new OpenRetry(30, TimeSpan.FromMilliseconds(25), TimeSpan.FromSeconds(3));
        // The native open blocks a pool thread. Start the server independently of that pool.
        var listening = Task.Factory.StartNew(() =>
        {
            Thread.Sleep(100);
            listener.Listen(1);
        }, CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default);
        using var channel = await ALLBlue.OpenAsync(endpoint, new OpenOptions(Interactive: true, Retry: retry), limit.Token);
        await listening;
        using var peer = await listener.AcceptAsync(limit.Token);
        channel.Write(new byte[] { 42 });
        var received = new byte[1];
        Assert.Equal(1, await peer.ReceiveAsync(received, SocketFlags.None, limit.Token));
        Assert.Equal(42, received[0]);
    }

    [Fact]
    public async Task DeadlineAndCancellationInterruptRetryDelay()
    {
        using var reserved = new Socket(SocketType.Stream, ProtocolType.Tcp);
        reserved.Bind(new IPEndPoint(IPAddress.Loopback, 0));
        var endpoint = new TcpEndpoint("127.0.0.1", checked((ushort)((IPEndPoint)reserved.LocalEndPoint!).Port));
        var retry = new OpenRetry(3, TimeSpan.FromSeconds(3), TimeSpan.FromMilliseconds(100));
        await Assert.ThrowsAsync<ALLBlueTimeoutException>(
            () => ALLBlue.OpenAsync(endpoint, retry: retry).AsTask().WaitAsync(TimeSpan.FromSeconds(1)));
        using var stop = new CancellationTokenSource(TimeSpan.FromMilliseconds(100));
        retry = retry with { Timeout = TimeSpan.FromSeconds(10) };
        await Assert.ThrowsAnyAsync<OperationCanceledException>(
            () => ALLBlue.OpenAsync(endpoint, retry: retry, ct: stop.Token).AsTask().WaitAsync(TimeSpan.FromSeconds(1)));
    }
}
