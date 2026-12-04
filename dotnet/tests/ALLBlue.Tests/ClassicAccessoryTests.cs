using AllBlue.Endpoints;
using AllBlue.Exceptions;
using Xunit;

namespace AllBlue.Tests;

public class ClassicAccessoryTests
{
    [Fact]
    public async Task AccessoryHostCapability()
    {
        if (Environment.GetEnvironmentVariable("ALLBLUE_MFI_FIXTURE") is not null) return;
        if (!OperatingSystem.IsIOS())
        {
            var unsupported = await Assert.ThrowsAsync<ALLBlueException>(
                () => ALLBlueClassic.ShowAccessoryPickerAsync().AsTask());
            Assert.Equal(ErrorCode.Unsupported, unsupported.Code);
        }

        if (!OperatingSystem.IsIOS() && !OperatingSystem.IsMacOS() && !OperatingSystem.IsMacCatalyst())
        {
            await using var watcher = ALLBlueClassic.WatchAccessoriesAsync().GetAsyncEnumerator();
            var unsupported = await Assert.ThrowsAsync<ALLBlueException>(() => watcher.MoveNextAsync().AsTask());
            Assert.Equal(ErrorCode.Unsupported, unsupported.Code);
        }
    }

    [Fact]
    public async Task AccessoryCancellationBeforeStartup()
    {
        using var cancel = new CancellationTokenSource();
        cancel.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(
            () => ALLBlueClassic.ShowAccessoryPickerAsync(ct: cancel.Token).AsTask());
        await using var watcher = ALLBlueClassic.WatchAccessoriesAsync(cancel.Token).GetAsyncEnumerator();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => watcher.MoveNextAsync().AsTask());
    }

    [Fact]
    public async Task AccessoryFixture()
    {
        if (Environment.GetEnvironmentVariable("ALLBLUE_MFI_FIXTURE") is null) return;
        using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(4));
        await Assert.ThrowsAsync<ALLBlueOperationCanceledException>(
            () => ALLBlueClassic.ShowAccessoryPickerAsync(ct: limit.Token).AsTask());
        await using (var watch = ALLBlueClassic.WatchAccessoriesAsync(limit.Token).GetAsyncEnumerator())
        {
            Assert.True(await watch.MoveNextAsync());
            await ALLBlueClassic.ShowAccessoryPickerAsync(ct: limit.Token);
            Assert.True(watch.Current.Attached);
            Assert.Equal("73", watch.Current.Device.Id);
            Assert.True(await watch.MoveNextAsync());
            Assert.False(watch.Current.Attached);
            Assert.Equal("73", watch.Current.Device.Id);
            var devices = await ALLBlue.DevicesAsync(Transport.Classic, ct: limit.Token);
            var selected = Assert.Single(devices, device => device.Id == "73");
            await using var channel = await ALLBlue.OpenAsync(
                new ClassicEndpoint(selected.Id, MfiProtocol: "com.example.meter"), limit.Token);
            await channel.WriteAsync(new byte[] { 0x41 }, limit.Token);
            var echo = new byte[1];
            await channel.ReadExactlyAsync(echo, limit.Token);
            Assert.Equal((byte)0x41, echo[0]);
        }
        await using var reopened = ALLBlueClassic.WatchAccessoriesAsync(limit.Token).GetAsyncEnumerator();
        Assert.True(await reopened.MoveNextAsync());
    }
}
