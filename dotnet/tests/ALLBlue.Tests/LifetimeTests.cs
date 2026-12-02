using AllBlue.Exceptions;
using Xunit;

namespace AllBlue.Tests;

public class LifetimeTests
{
    [Fact]
    public async Task WatchersReceiveTenThousandFragmentsIndependently()
    {
        using var loop = new Loopback();
        var ch = loop.Channel;
        using var stop = new CancellationTokenSource(TimeSpan.FromSeconds(20));
        await using var a = ch.WatchAsync(stop.Token).GetAsyncEnumerator();
        await using var b = ch.WatchAsync(stop.Token).GetAsyncEnumerator();
        byte[] frame = new byte[64];
        for (int i = 0; i < 10000; i++)
        {
            var nextA = a.MoveNextAsync();
            var nextB = b.MoveNextAsync();
            frame[0] = (byte)i;
            ch.Write(frame);
            Assert.True(await nextA);
            Assert.True(await nextB);
            Assert.Equal(frame, a.Current.ToArray());
            Assert.Equal(frame, b.Current.ToArray());
            if ((i & 1) == 0) ch.ClearReadBuffer();
            else Assert.Equal(frame, await ch.ReadExactAsync(64, TimeSpan.FromSeconds(2), stop.Token));
        }
    }

    [Fact]
    public async Task ClosingRacesPendingReadsWithoutFreeingActiveHandles()
    {
        for (int i = 0; i < 1000; i++)
        {
            using var loop = new Loopback();
            var read = loop.Channel.ReadAsync(1, TimeSpan.FromSeconds(5)).AsTask();
            loop.Channel.Close();
            var failure = await Record.ExceptionAsync(() => read);
            Assert.True(failure is ObjectDisposedException or ALLBlueException { Code: ErrorCode.Disconnected });
            Assert.Equal(1, loop.Destroyed);
        }
    }

    [Fact]
    public async Task CancellationDrainsEvenWhileConsumerIsPaused()
    {
        using var loop = new Loopback();
        using var cancel = new CancellationTokenSource();
        await using var watcher = loop.Channel.WatchAsync(cancel.Token).GetAsyncEnumerator();
        var first = watcher.MoveNextAsync();
        loop.Channel.Write(new byte[] { 1 });
        Assert.True(await first);
        cancel.Cancel();
        loop.Channel.Close();
        Assert.Equal(1, loop.Destroyed);
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => watcher.MoveNextAsync().AsTask());
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task DisposeDrainsPendingStateRead(bool cancelFirst)
    {
        using var loop = new Loopback();
        using var stop = new CancellationTokenSource();
        var watcher = loop.Channel.WatchStateAsync(stop.Token).GetAsyncEnumerator();
        var move = watcher.MoveNextAsync().AsTask();
        if (move.IsCompletedSuccessfully && await move) move = watcher.MoveNextAsync().AsTask();
        Assert.False(move.IsCompleted);
        if (cancelFirst) stop.Cancel();
        await watcher.DisposeAsync().AsTask().WaitAsync(TimeSpan.FromSeconds(3));
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => move);
        loop.Channel.Close();
        Assert.Equal(1, loop.Destroyed);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task UnregisterWaitsForActiveParser(bool close)
    {
        using var loop = new Loopback();
        using var entered = new ManualResetEventSlim();
        using var leave = new ManualResetEventSlim();
        using var retiring = new ManualResetEventSlim();
        loop.Channel.SetCustomFlow(new(0, 0, bytes =>
        {
            entered.Set();
            leave.Wait(TimeSpan.FromSeconds(5));
            return new(bytes[0], 16);
        }));
        var deliver = Task.Run(() => loop.Flow([2]));
        Assert.True(entered.Wait(TimeSpan.FromSeconds(3)));
        var retire = Task.Run(() =>
        {
            retiring.Set();
            if (close) loop.Channel.Close();
            else loop.Channel.SetCustomFlow(null);
        });
        Assert.True(retiring.Wait(TimeSpan.FromSeconds(3)));
        try
        {
            await Task.Delay(25);
            Assert.False(retire.IsCompleted);
            GC.Collect(2, GCCollectionMode.Forced, true, true);
        }
        finally { leave.Set(); }
        await Task.WhenAll(deliver, retire).WaitAsync(TimeSpan.FromSeconds(3));
    }
}
