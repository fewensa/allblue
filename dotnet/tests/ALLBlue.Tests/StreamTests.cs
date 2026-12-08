using System.Security.Cryptography;
using System.Text;
using AllBlue.Endpoints;
using AllBlue.Exceptions;
using Xunit;

namespace AllBlue.Tests;

[Collection(nameof(NativeDiscoveryCollection))]
public class StreamTests
{
    private static readonly TimeSpan Limit = TimeSpan.FromSeconds(5);

    [Fact]
    public async Task WatchPacketsPreservesBoundaries()
    {
        using var loop = new Loopback();
        using var timeout = new CancellationTokenSource(Limit);
        await using var packets = loop.Channel.WatchPacketsAsync(timeout.Token).GetAsyncEnumerator();
        var first = packets.MoveNextAsync();
        byte[] a = [1, 2], b = [3, 4, 5];
        loop.Channel.Write(a);
        loop.Channel.Write(b);
        Assert.True(await first);
        Assert.Equal(a, packets.Current.Data.ToArray());
        Assert.Null(packets.Current.ServiceUuid);
        Assert.Null(packets.Current.CharacteristicUuid);
        Assert.True(await packets.MoveNextAsync());
        Assert.Equal(b, packets.Current.Data.ToArray());
    }

    [Fact]
    public void DiscoveredUsbEndpointPreservesId()
    {
        var device = new ALLBlueDevice("usb:port-2", null, Transport.Usb, new DeviceDetail.UsbDetail(1, 2, null, 0));
        Assert.Equal(device.Id, Assert.IsType<UsbEndpoint>(device.ToEndpoint()).DeviceId);
    }

    [Fact]
    public async Task TeeSurvivesCollectionAndClear()
    {
        using var loop = new Loopback();
        var ch = loop.Channel;
        Assert.Equal(ConnectionState.Connected, ch.State);
        Assert.Equal(64, ch.MaxPacketSize);
        using var timeout = new CancellationTokenSource(Limit);
        await using var a = ch.WatchAsync(timeout.Token).GetAsyncEnumerator();
        await using var b = ch.WatchAsync(timeout.Token).GetAsyncEnumerator();
        var first = a.MoveNextAsync();
        var second = b.MoveNextAsync();
        GC.Collect(2, GCCollectionMode.Forced, true, true);
        GC.WaitForPendingFinalizers();
        ch.Write(new byte[] { 1, 2 }, WriteMode.SinglePacket);
        ch.ClearReadBuffer();
        Assert.Empty(ch.TryRead());
        Assert.True(await first);
        Assert.True(await second);
        Assert.Equal(new byte[] { 1, 2 }, a.Current.ToArray());
        Assert.Equal(a.Current.ToArray(), b.Current.ToArray());
        byte[] expected = [3, 4, 5];
        await ch.WriteAsync(expected, WriteMode.Chunked, timeout.Token);
        Assert.Equal(expected, await ch.ReadExactAsync(3, Limit, timeout.Token));
        Assert.True(await a.MoveNextAsync());
        Assert.Equal(expected, a.Current.ToArray());
    }

    [Fact]
    public async Task StreamAdaptersAndLargeCopy()
    {
        using var loop = new Loopback();
        using Stream stream = loop.Channel;
        using var writer = new StreamWriter(stream, Encoding.ASCII, leaveOpen: true);
        using var reader = new StreamReader(stream, Encoding.ASCII, leaveOpen: true);
        await writer.WriteLineAsync("round trip");
        await writer.FlushAsync();
        Assert.Equal("round trip", await reader.ReadLineAsync());
        byte[] payload = new byte[2 * 1024 * 1024];
        new Random(39).NextBytes(payload);
        using var source = new MemoryStream(payload);
        await source.CopyToAsync(stream);
        Assert.Equal(SHA256.HashData(payload), SHA256.HashData(await loop.Channel.ReadExactAsync(payload.Length, Limit)));
    }

    [Fact]
    public async Task ModesUseNativeCreditsAndParserAllocatesNothing()
    {
        using var loop = new Loopback();
        byte[] packet = [1, 2];
        loop.Flow(packet);
        await loop.Channel.WriteAsync(packet, WriteMode.IvtFf03);
        Assert.Equal(packet, loop.Channel.ReadExact(2, Limit));
        Assert.Equal(1000, (int)WriteMode.CustomFlow);
        Assert.Equal(1000, (int)BleProfile.Custom);
        int parsed = 0;
        loop.Channel.SetCustomFlow(new(0, 0, bytes => { parsed++; return new(bytes[0], 16); }));
        GC.Collect(2, GCCollectionMode.Forced, true, true);
        for (int i = 0; i < 2048; i++) loop.Flow(packet);
        long allocated = MeasureFlow(loop, packet);
        Assert.Equal(0, allocated);
        loop.Channel.Write(packet, WriteMode.CustomFlow);
        Assert.Equal(packet, loop.Channel.TryRead());
        loop.Channel.SetCustomFlow(null);
        loop.Flow(packet);
        Assert.Equal(27048, parsed);
    }

    private static long MeasureFlow(Loopback loop, byte[] packet)
    {
        long before = GC.GetAllocatedBytesForCurrentThread();
        for (int i = 0; i < 25000; i++) loop.Flow(packet);
        return GC.GetAllocatedBytesForCurrentThread() - before;
    }

    [Fact]
    public async Task ReadAndStateWatchCancelAndDispose()
    {
        using var loop = new Loopback();
        var ch = loop.Channel;
        using var cancel = new CancellationTokenSource();
        var read = ch.ReadAsync(32, Timeout.InfiniteTimeSpan, cancel.Token).AsTask();
        cancel.CancelAfter(50);
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => read.WaitAsync(Limit));
        Assert.Throws<ALLBlueTimeoutException>(() => ch.ReadExact(1, TimeSpan.Zero));
        using var timeout = new CancellationTokenSource(Limit);
        await using (var states = ch.WatchStateAsync(timeout.Token).GetAsyncEnumerator())
        {
            var next = states.MoveNextAsync();
            loop.State(ConnectionState.Disconnecting);
            Assert.True(await next);
            Assert.Equal(ConnectionState.Disconnecting, states.Current);
        }
        var pending = ch.ReadAsync(1, Limit).AsTask();
        await Task.Delay(20);
        await ch.DisposeAsync();
        await Assert.ThrowsAsync<ALLBlueException>(() => pending.WaitAsync(Limit));
        ch.Close();
        Assert.Equal(1, loop.Destroyed);
    }

    [Fact]
    public async Task DiscoveryCancellationAndSnapshotFiltering()
    {
        Assert.Empty(await ALLBlue.DevicesAsync(Transport.Serial, _ => false));
        using var cancel = new CancellationTokenSource(100);
        await Assert.ThrowsAnyAsync<OperationCanceledException>(async () =>
        {
            await foreach (var _ in ALLBlue.DiscoverAsync(Transport.Serial, _ => false, cancel.Token)) { }
        });
    }
}
