using System.Runtime.CompilerServices;
using AllBlue.Interop;

namespace AllBlue;

public enum PacketKind : byte { Data, FlowControl }
public sealed record ALLBluePacket(ReadOnlyMemory<byte> Data, string? ServiceUuid = null, string? CharacteristicUuid = null)
{
    public PacketKind Kind { get; init; }
    public string? RemoteIp { get; init; }
    public ushort? RemotePort { get; init; }
    public string? Source { get; init; }
}

public sealed partial class ALLBlueChannel
{
    public async IAsyncEnumerable<ReadOnlyMemory<byte>> WatchAsync([EnumeratorCancellation] CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();
        using var events = new DataEvents();
        using var watcher = new SafeWatcherHandle(handle, events);
        watcher.Start(WatchKind.Data);
        using var cancellation = watcher.DrainOnCancellation(ct);
        while (true)
        {
            ct.ThrowIfCancellationRequested();
            if (events.Take(out var chunk)) yield return chunk;
            else if (events.Ended) { if (handle.Open) CheckTerminalError(); yield break; }
            else await events.WaitAsync(ct).ConfigureAwait(false);
        }
    }

    public async IAsyncEnumerable<ALLBluePacket> WatchPacketsAsync([EnumeratorCancellation] CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();
        using var events = new PacketEvents();
        using var watcher = new SafeWatcherHandle(handle, events);
        watcher.Start(WatchKind.Packets);
        using var cancellation = watcher.DrainOnCancellation(ct);
        while (true)
        {
            ct.ThrowIfCancellationRequested();
            if (events.Take(out var chunk)) yield return chunk;
            else if (events.Ended) { if (handle.Open) CheckTerminalError(); yield break; }
            else await events.WaitAsync(ct).ConfigureAwait(false);
        }
    }

    public IAsyncEnumerable<ConnectionState> WatchStateAsync(CancellationToken ct = default) => new CancellableWatch<ConnectionState>(StateChanges, ct);

    internal async IAsyncEnumerable<ConnectionState> StateChanges([EnumeratorCancellation] CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();
        using var events = new StateEvents();
        using var watcher = new SafeWatcherHandle(handle, events);
        watcher.Start(WatchKind.State);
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
