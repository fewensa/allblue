using AllBlue.Internal;

namespace AllBlue.Hid.Interop;

internal sealed class SafeDiscovererHandle(Doorbell bell) : SubscriptionHandle(bell)
{
    protected override void Drain(nint value) => Native.DiscoveryWatcherClose(value);
}

internal static unsafe class Discovery
{
    internal static IReadOnlyList<ALLBlueHidInfo> Snapshot(Func<ALLBlueHidInfo, bool>? filter)
    {
        Errors.Check(Native.Devices(0, 0, out var list, out var count));
        try
        {
            var result = new List<ALLBlueHidInfo>(checked((int)count));
            for (int i = 0; i < (int)count; i++)
            {
                var item = list[i].Copy();
                if (filter?.Invoke(item) != false) result.Add(item);
            }
            return result;
        }
        finally { Native.DevicesFree(list, count); }
    }

    internal static SafeDiscovererHandle Start(Doorbell bell)
    {
        var handle = new SafeDiscovererHandle(bell);
        try
        {
            Errors.Check(Native.DiscoveryWatcherOpen(0, &Doorbell.Notify, handle.Context, out var discoverer));
            handle.Attach(discoverer);
            return handle;
        }
        catch { handle.Failed(); throw; }
    }

    internal static ALLBlueHidInfo? Next(SafeDiscovererHandle watcher, CancellationToken ct)
    {
        HidInfo* info;
        try { Errors.Check(Native.DiscoveryWatcherNext(watcher, out info), ct); }
        catch (ObjectDisposedException) when (ct.IsCancellationRequested)
        {
            throw new OperationCanceledException(ct);
        }
        if (info == null) return null;
        try { return info->Copy(); }
        finally { Native.DevicesFree(info, 1); }
    }

}
