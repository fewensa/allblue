using System.Runtime.CompilerServices;
using AllBlue.Interop;

namespace AllBlue;

public sealed record AccessoryEvent(bool Attached, ALLBlueDevice Device);

public static class ALLBlueClassic
{
    /// <summary>Show the iOS picker. Refresh Classic devices and select by ID after success.</summary>
    public static async ValueTask ShowAccessoryPickerAsync(TimeSpan? timeout = null, CancellationToken ct = default)
    {
        uint milliseconds = checked((uint)Math.Ceiling((timeout ?? TimeSpan.FromSeconds(60)).TotalMilliseconds));
        await Task.Run(() => Errors.Check(Native.ShowAccessoryPicker(milliseconds), ct), ct)
            .WaitAsync(ct).ConfigureAwait(false);
    }

    /// <summary>Observe subsequent events. Query Classic devices for the initial snapshot.</summary>
    public static async IAsyncEnumerable<AccessoryEvent> WatchAccessoriesAsync(
        [EnumeratorCancellation] CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();
        Errors.Check(Native.WatchAccessories(out var raw), ct);
        using var watch = new AccessoryWatcherHandle(raw);
        using var registration = ct.Register(() => Native.StopAccessories(watch));
        while (true)
        {
            var item = await Task.Run(() => Read(watch, ct), ct).ConfigureAwait(false);
            ct.ThrowIfCancellationRequested();
            if (item is null) yield break;
            yield return item;
        }
    }

    private static unsafe AccessoryEvent? Read(AccessoryWatcherHandle watch, CancellationToken ct)
    {
        Errors.Check(Native.NextAccessory(watch, 1, out byte attached, out DeviceInfo* device), ct);
        if (device == null) return null;
        try { return new AccessoryEvent(attached != 0, device->Copy()); }
        finally { Native.DevicesFree(device, 1); }
    }
}
