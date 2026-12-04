using Xunit;

namespace AllBlue.Hid.Tests;

public partial class HidTests
{
    [Fact]
    public async Task CurrentStateAndWaitCancellation()
    {
        using var stop = new CancellationTokenSource(TimeSpan.FromSeconds(4));
        await using var states = ALLBlueHidDevice.WatchDiscoveryStateAsync(stop.Token).GetAsyncEnumerator();
        Assert.True(await states.MoveNextAsync());
        Assert.False(states.Current);
        Assert.False(ALLBlueHidDevice.IsDiscovering());
        using var scan = CancellationTokenSource.CreateLinkedTokenSource(stop.Token);
        await using var devices = ALLBlueHidDevice.DiscoverAsync(_ => false, scan.Token).GetAsyncEnumerator();
        var arrival = devices.MoveNextAsync().AsTask();
        Assert.True(await states.MoveNextAsync());
        Assert.True(states.Current);
        scan.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => arrival);
        Assert.True(await states.MoveNextAsync());
        Assert.False(states.Current);
        var waiting = states.MoveNextAsync().AsTask();
        stop.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => waiting.WaitAsync(TimeSpan.FromSeconds(1)));
    }
}
