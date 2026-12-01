using System.Diagnostics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Threading.Channels;
using Microsoft.Win32.SafeHandles;

namespace AllBlue.Internal;

// A native thread only sets an existing event. The managed wait callback can
// schedule the async reader without running user code on the native stack.
internal class Doorbell : IDisposable
{
    private readonly AutoResetEvent ready = new(false);
    private readonly Channel<byte> signals = Channel.CreateBounded<byte>(1);
    private readonly RegisteredWaitHandle wait;

    internal Doorbell() => wait = ThreadPool.RegisterWaitForSingleObject(ready,
        static (state, _) => ((ChannelWriter<byte>)state!).TryWrite(0), signals.Writer, -1, false);
    internal void Ring() => ready.Set();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    internal static void Notify(nint context) => ((Doorbell)GCHandle.FromIntPtr(context).Target!).Ring();

    internal async ValueTask WaitAsync(CancellationToken ct)
    {
        try { await signals.Reader.ReadAsync(ct).ConfigureAwait(false); }
        catch (ChannelClosedException) when (ct.IsCancellationRequested) { ct.ThrowIfCancellationRequested(); }
    }
    private int disposed;
    public void Dispose()
    {
        if (Interlocked.Exchange(ref disposed, 1) != 0) return;
        wait.Unregister(null);
        ready.Dispose();
        signals.Writer.TryComplete();
    }
}

internal abstract class SubscriptionHandle : SafeHandleZeroOrMinusOneIsInvalid
{
    private GCHandle context;
    protected SubscriptionHandle(Doorbell bell) : base(true) => context = GCHandle.Alloc(bell);
    internal CancellationTokenRegistration DrainOnCancellation(CancellationToken ct) =>
        ct.UnsafeRegister(static state => ((SubscriptionHandle)state!).Dispose(), this);
    internal nint Context => GCHandle.ToIntPtr(context);
    internal void Attach(nint value) => SetHandle(value);
    // Registration failed before the ABI took ownership.
    internal void Failed() { context.Free(); SetHandleAsInvalid(); }
    protected abstract void Drain(nint value);
    protected override bool ReleaseHandle()
    {
        Drain(handle);
        ((Doorbell)context.Target!).Dispose();
        context.Free();
        return true;
    }
}

internal readonly struct ReadDeadline
{
    private readonly long start;
    private readonly long total;
    internal ReadDeadline(TimeSpan timeout)
    {
        if (timeout != Timeout.InfiniteTimeSpan && (timeout < TimeSpan.Zero || timeout.TotalMilliseconds > uint.MaxValue))
            throw new ArgumentOutOfRangeException(nameof(timeout));
        start = Stopwatch.GetTimestamp();
        total = timeout == Timeout.InfiniteTimeSpan ? -1 : (long)Math.Ceiling(timeout.TotalMilliseconds);
    }
    internal long Next(CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        long remaining = total < 0 ? uint.MaxValue : Math.Max(0, total - (long)Stopwatch.GetElapsedTime(start).TotalMilliseconds);
        return ct.CanBeCanceled ? Math.Min(50, remaining) : remaining;
    }
    internal bool Retry => total < 0 || Stopwatch.GetElapsedTime(start).TotalMilliseconds < total;
}
