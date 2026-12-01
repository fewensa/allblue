using System.Runtime.CompilerServices;
using AllBlue.Interop;

namespace AllBlue;

public sealed partial class ALLBlueChannel
{
    public async IAsyncEnumerable<ReadOnlyMemory<byte>> WatchAsync([EnumeratorCancellation] CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();
        using var events = new DataEvents();
        using var watcher = new SafeWatcherHandle(handle, events);
        watcher.Start(data: true);
        using var cancellation = watcher.DrainOnCancellation(ct);
        while (true)
        {
            ct.ThrowIfCancellationRequested();
            if (events.Take(out var chunk)) yield return chunk;
            else if (events.Ended) yield break;
            else await events.WaitAsync(ct).ConfigureAwait(false);
        }
    }

    public async IAsyncEnumerable<ConnectionState> WatchStateAsync([EnumeratorCancellation] CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();
        using var events = new StateEvents();
        using var watcher = new SafeWatcherHandle(handle, events);
        watcher.Start(data: false);
        using var cancellation = watcher.DrainOnCancellation(ct);
        while (true)
        {
            ct.ThrowIfCancellationRequested();
            if (events.Take(out var state))
            {
                yield return state;
                if (state == ConnectionState.Disconnected) yield break;
            }
            else await events.WaitAsync(ct).ConfigureAwait(false);
        }
    }
}
