using System.Runtime.CompilerServices;
using Microsoft.Win32.SafeHandles;

namespace AllBlue.Interop;

internal sealed class BleObserverHandle : SafeHandleZeroOrMinusOneIsInvalid
{
    internal BleObserverHandle(nint value) : base(true) => SetHandle(value);
    internal CancellationTokenRegistration CancelWith(CancellationToken ct) =>
        ct.UnsafeRegister(static value => Native.CancelObserver((BleObserverHandle)value!), this);
    protected override bool ReleaseHandle() { Native.FreeObserver(handle); return true; }
}

internal static class BleObservers
{
    internal static async IAsyncEnumerable<BleAdapterState> AdapterStates([EnumeratorCancellation] CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        Errors.Check(Native.WatchAdapter(out var raw));
        using var watcher = new BleObserverHandle(raw);
        using var cancel = watcher.CancelWith(ct);
        while (true)
        {
            yield return await Task.Run(() => {
                Errors.Check(Native.NextAdapter(watcher, uint.MaxValue, out var state), ct);
                return state;
            }, ct).ConfigureAwait(false);
        }
    }

    internal static async IAsyncEnumerable<BleMtu> MtuChanges(SafeChannelHandle channel, [EnumeratorCancellation] CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        Errors.Check(Native.WatchMtu(channel, out var raw));
        using var watcher = new BleObserverHandle(raw);
        using var cancel = watcher.CancelWith(ct);
        while (true)
        {
            yield return await Task.Run(() => {
                Errors.Check(Native.NextMtu(watcher, uint.MaxValue, out var mtu), ct);
                return mtu.Copy();
            }, ct).ConfigureAwait(false);
        }
    }
}
