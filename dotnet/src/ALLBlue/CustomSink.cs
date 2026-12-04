using AllBlue.Interop;
using Microsoft.Win32.SafeHandles;

namespace AllBlue;

/// <summary>A single attachment. Late events after detachment are ignored.</summary>
public sealed class CustomSink
{
    private sealed class SinkHandle : SafeHandleZeroOrMinusOneIsInvalid
    {
        internal SinkHandle(nint value) : base(true) => SetHandle(value);
        protected override bool ReleaseHandle() { Native.FreeSink(handle); return true; }
    }
    private readonly SinkHandle sink;
    private int detached;

    internal CustomSink(nint value) => sink = new(value);

    private bool Hold()
    {
        if (Volatile.Read(ref detached) != 0) return false;
        bool held = false;
        try { sink.DangerousAddRef(ref held); }
        catch (ObjectDisposedException) { return false; }
        return held;
    }

    internal void Retire()
    {
        Interlocked.Exchange(ref detached, 1);
        sink.Dispose();
    }

    /// <summary>Pass each complete datagram in a separate call for a datagram driver.</summary>
    public void PushData(ReadOnlySpan<byte> bytes) => Push(bytes, false);
    public void PushFlowControl(ReadOnlySpan<byte> bytes) => Push(bytes, true);

    private unsafe void Push(ReadOnlySpan<byte> bytes, bool flow)
    {
        if (!Hold()) return;
        try
        {
            fixed (byte* p = bytes)
            {
                if (flow) Native.PushFlowControl(sink.DangerousGetHandle(), p, (nuint)bytes.Length);
                else Native.PushData(sink.DangerousGetHandle(), p, (nuint)bytes.Length);
            }
        }
        finally { sink.DangerousRelease(); }
    }

    public void NotifyWriteReady()
    {
        if (!Hold()) return;
        try { Native.CustomReady(sink.DangerousGetHandle()); }
        finally { sink.DangerousRelease(); }
    }

    public void Disconnect(DisconnectKind cause)
    {
        if (!Hold()) return;
        try { Errors.Check(Native.DisconnectSink(sink.DangerousGetHandle(), cause)); }
        finally { sink.DangerousRelease(); }
    }
}

/// <summary>Borrowed for one synchronous WritePacket callback.</summary>
public readonly unsafe ref struct CustomWriteContext
{
    private readonly CustomWriteInfo* write;
    internal CustomWriteContext(CustomWriteInfo* write) => this.write = write;
    public bool IsCancellationRequested => write->Cancelled(write->Context) != 0;
    public void Submitted()
    {
        if (write->Submitted != null) write->Submitted(write->Context);
    }
}
