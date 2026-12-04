using System.Runtime.CompilerServices;
using AllBlue.Hid.Interop;

namespace AllBlue.Hid;

public sealed partial class ALLBlueHidDevice
{
    public static bool IsDiscovering()
    {
        Errors.Check(Native.IsDiscovering(out byte state));
        return state != 0;
    }

    /// <summary>Yields the current activity, then each transition until cancelled.</summary>
    public static async IAsyncEnumerable<bool> WatchDiscoveryStateAsync([EnumeratorCancellation] CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();
        Errors.Check(Native.WatchDiscoveryState(out var raw));
        using var watch = new DiscoveryStateHandle(raw);
        using var registration = ct.Register(() => Native.StopDiscoveryState(watch));
        while (true)
        {
            int state = await Task.Run(() =>
            {
                Errors.Check(Native.NextDiscoveryState(watch, 1, out int value));
                return value;
            }, ct).ConfigureAwait(false);
            ct.ThrowIfCancellationRequested();
            if (state < 0) yield break;
            yield return state != 0;
        }
    }
}
