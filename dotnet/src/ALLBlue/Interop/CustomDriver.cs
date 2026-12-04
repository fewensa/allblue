using AllBlue.Endpoints;
using AllBlue.Exceptions;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace AllBlue.Interop;

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CustomWriteInfo
{
    internal uint Size;
    internal nint Context;
    internal delegate* unmanaged[Cdecl]<nint, byte> Cancelled;
    internal delegate* unmanaged[Cdecl]<nint, void> Submitted;
}

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct ExternalDriverTable
{
    internal uint Size;
    internal nint Context;
    internal DriverFraming Framing;
    internal WriteConfirmation Confirmation;
    internal byte ObservesSubmission;
    internal delegate* unmanaged[Cdecl]<nint, nint, int> Attach;
    internal delegate* unmanaged[Cdecl]<nint, nint, void> Detach;
    internal delegate* unmanaged[Cdecl]<nint, nuint> MaxPacket;
    internal delegate* unmanaged[Cdecl]<nint, byte> Ready;
    internal delegate* unmanaged[Cdecl]<nint, byte*, nuint, CustomWriteInfo*, nuint*, byte*, int> Write;
    internal delegate* unmanaged[Cdecl]<nint, int> Close;
    internal delegate* unmanaged[Cdecl]<nint, void> Destroy;
    internal ExternalGattTable* Gatt;
}

internal static unsafe partial class Native
{
    [LibraryImport("allblue", EntryPoint = "allblue_open_custom_v2")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int OpenExternal(ExternalDriverTable* table, DriverOwnership ownership, nuint ring, WriteMode mode, out nint ch);

    [LibraryImport("allblue", EntryPoint = "allblue_custom_sink_notify_write_ready")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void CustomReady(nint sink);
}

internal sealed unsafe partial class ExternalDriver(ICustomDriver driver)
{
    private nint context;
    private CustomSink? sink;

    internal static nint Open(CustomEndpoint ep)
    {
        ArgumentNullException.ThrowIfNull(ep.Driver);
        var bridge = new ExternalDriver(ep.Driver);
        var table = new ExternalDriverTable { Size = (uint)sizeof(ExternalDriverTable),
            Framing = ep.Driver.Framing, Confirmation = ep.Driver.Confirmation,
            ObservesSubmission = (byte)(ep.Driver.ObservesSubmission ? 1 : 0),
            Attach = &Attach, Detach = &Detach, MaxPacket = &MaxPacket, Ready = &Ready,
            Write = &Write, Close = &Close, Destroy = &Destroy };
        ExternalGattTable gatt = default;
        if (ep.Driver is ICustomGattDriver provider)
        {
            gatt = GattTable(provider);
            table.Gatt = &gatt;
        }
        bridge.context = table.Context = GCHandle.ToIntPtr(GCHandle.Alloc(bridge));
        try
        {
            Errors.Check(Native.OpenExternal(&table, ep.Ownership, ep.RingCapacity, ep.WriteMode, out var ch));
            return ch;
        }
        catch { bridge.Release(); throw; }
    }

    private static ExternalDriver From(nint ctx) => (ExternalDriver)GCHandle.FromIntPtr(ctx).Target!;
    private void Release()
    {
        nint value = Interlocked.Exchange(ref context, 0);
        if (value != 0) GCHandle.FromIntPtr(value).Free();
    }
    private static int Status(Exception ex) => (int)(ex switch {
        ALLBlueException e => e.Code, TimeoutException => ErrorCode.Timeout,
        OperationCanceledException => ErrorCode.Cancelled, ArgumentException => ErrorCode.InvalidArgument,
        ObjectDisposedException => ErrorCode.Disconnected, _ => ErrorCode.Io });

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Attach(nint ctx, nint raw)
    {
        var bridge = From(ctx);
        try { bridge.sink = new(raw); bridge.Driver.Attach(bridge.sink); return 0; }
        catch (Exception ex) { return Status(ex); }
    }

    private ICustomDriver Driver => driver;

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Detach(nint ctx, nint raw)
    {
        var bridge = From(ctx);
        var sink = Interlocked.Exchange(ref bridge.sink, null);
        if (sink == null) { Native.FreeSink(raw); return; }
        sink.Retire();
        try { bridge.Driver.Detach(sink); }
        catch (Exception) { /* Detach has no native error return. */ }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Write(nint ctx, byte* bytes, nuint n, CustomWriteInfo* write, nuint* confirmed, byte* unknown)
    {
        try
        {
            var result = From(ctx).Driver.WritePacket(new ReadOnlySpan<byte>(bytes, checked((int)n)), new(write));
            if (result.ConfirmedBytes > n) return (int)ErrorCode.InvalidArgument;
            *confirmed = result.ConfirmedBytes;
            *unknown = (byte)(result.DeliveryUnknown ? 1 : 0);
            return result.Error is { } code ? (int)code : 0;
        }
        catch (Exception ex) { *unknown = 1; return Status(ex); }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static nuint MaxPacket(nint ctx) { try { return From(ctx).Driver.MaxPacketSize; } catch { return 0; } }
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte Ready(nint ctx) { try { return (byte)(From(ctx).Driver.IsWriteReady ? 1 : 0); } catch { return 0; } }
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Close(nint ctx) { try { From(ctx).Driver.Close(); return 0; } catch (Exception ex) { return Status(ex); } }
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Destroy(nint ctx) => From(ctx).Release();
}
