using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
using AllBlue.Internal;

namespace AllBlue.Hid.Interop;

internal static class Errors
{
    private const int Cancelled = -11;

    internal static void Check(int status, CancellationToken token = default)
    {
        if (status == 0) return;
        var message = Marshal.PtrToStringUTF8(Native.LastError()) ?? $"HID error {status}";
        Throw(status, message, token);
    }

    internal static void Throw(int status, string message, CancellationToken token)
    {
        if (status == Cancelled) throw new OperationCanceledException(message, token);
        if (status == -4) throw new TimeoutException(message);
        throw new ALLBlueHidException(status, message);
    }
}

internal sealed class SafeHidHandle : SafeHandleZeroOrMinusOneIsInvalid
{
    internal SafeHidHandle(nint value) : base(true) => SetHandle(value);
    protected override bool ReleaseHandle() { Native.Free(handle); return true; }
    internal void CloseDevice()
    {
        lock (this)
        {
            if (closing) return;
            closing = true;
            try { Errors.Check(Native.Close(handle)); }
            finally { Dispose(); }
        }
    }
    private bool closing;
}

internal sealed class SafeReportWatcher(Doorbell bell) : SubscriptionHandle(bell)
{
    protected override void Drain(nint value) => Native.WatchClose(value);
}

internal static unsafe class ReportIo
{
    internal static void WriteLegacy(SafeHidHandle device, byte id, ReadOnlySpan<byte> payload)
    {
        fixed (byte* p = payload)
        {
            Errors.Check(Native.Write(device, id, p, (nuint)payload.Length, out var written));
            if (written != (nuint)payload.Length) throw new IOException("Incomplete HID output report.");
        }
    }

    internal static void SendFeature(SafeHidHandle device, byte id, ReadOnlySpan<byte> payload)
    {
        fixed (byte* p = payload)
            Errors.Check(Native.SendFeature(device, id, p, (nuint)payload.Length));
    }

    internal static byte[] Feature(SafeHidHandle device, byte id, int capacity)
    {
        byte[] bytes = new byte[capacity];
        fixed (byte* p = bytes)
        {
            Errors.Check(Native.GetFeature(device, id, p, (nuint)bytes.Length, out var n));
            return bytes.AsSpan(0, checked((int)n)).ToArray();
        }
    }

    internal static HidInputReport Read(SafeHidHandle device, int capacity, TimeSpan timeout, CancellationToken ct)
    {
        byte[] bytes = new byte[capacity];
        var deadline = new ReadDeadline(timeout);
        fixed (byte* p = bytes)
        {
            while (true)
            {
                int status = Native.Read(device, out byte id, p, (nuint)capacity, deadline.Next(ct), out var n);
                if (status == -4 && deadline.Retry) continue;
                Errors.Check(status, ct);
                return new(id, bytes.AsSpan(0, checked((int)n)).ToArray());
            }
        }
    }

    internal static SafeReportWatcher Watch(SafeHidHandle device, Doorbell bell)
    {
        var handle = new SafeReportWatcher(bell);
        try
        {
            Errors.Check(Native.Watch(device, 0, &Doorbell.Notify, handle.Context, out var watcher));
            handle.Attach(watcher);
            return handle;
        }
        catch { handle.Failed(); throw; }
    }

    internal static HidInputReport? Next(SafeReportWatcher watcher, ref byte[] buffer, CancellationToken stop, out bool ended)
    {
        ended = false;
        while (true)
        {
            fixed (byte* p = buffer)
            {
                int status;
                byte id;
                nuint n;
                try { status = Native.WatchRead(watcher, out id, p, (nuint)buffer.Length, out n); }
                catch (ObjectDisposedException) when (stop.IsCancellationRequested) { ended = true; return null; }
                if (status == -4) return null;
                if (status == -5) { ended = true; return null; }
                if (status != -6)
                {
                    Errors.Check(status);
                    return new(id, buffer.AsSpan(0, checked((int)n)).ToArray());
                }
            }
            // The ABI retains a short-buffer report for retry.
            buffer = new byte[checked(buffer.Length * 2)];
        }
    }
}
