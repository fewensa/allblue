using AllBlue.Exceptions;
using Xunit;

namespace AllBlue.Tests;

public class ClassicAccessoryTests
{
    [Fact]
    public async Task AccessoryHostCapability()
    {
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
}
