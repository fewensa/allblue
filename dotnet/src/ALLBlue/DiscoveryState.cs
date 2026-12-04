using System.Runtime.CompilerServices;
using AllBlue.Interop;

namespace AllBlue;

public static partial class ALLBlue
{
    public static bool IsDiscovering(Transport transport = Transport.All)
    {
        Errors.Check(Native.IsDiscovering(transport, out byte state));
        return state != 0;
    }

    /// <summary>Yields the current activity, then each transition until cancelled.</summary>
    public static async IAsyncEnumerable<bool> WatchDiscoveryStateAsync(Transport transport = Transport.All,
        [EnumeratorCancellation] CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();
        Errors.Check(Native.WatchDiscoveryState(transport, out var raw));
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
