using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using AllBlue.Interop;

namespace AllBlue.Tests;

internal sealed unsafe class Loopback : IDisposable
{
    internal ALLBlueChannel Channel { get; }
    private nint sink;
    private readonly object sinkGate = new();
    internal int Destroyed;
    internal Loopback()
    {
        var ctx = GCHandle.Alloc(this);
        var driver = new DriverTable { Size = (uint)sizeof(DriverTable), Context = GCHandle.ToIntPtr(ctx),
            Bind = &Bind, MaxPacket = &MaxPacket, Ready = &Ready, Write = &Write, Close = &Close, Destroy = &Destroy };
        Errors.Check(Native.OpenCustom(&driver, 4 * 1024 * 1024, WriteMode.Chunked, out var channel));
        Channel = new(new SafeChannelHandle(channel));
    }
    private static Loopback Self(nint context) => (Loopback)GCHandle.FromIntPtr(context).Target!;
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Bind(nint context, nint sink) => Self(context).sink = sink;
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static nuint MaxPacket(nint _) => 64;
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte Ready(nint _) => 1;
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Close(nint _) => 0;
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Write(nint context, byte* bytes, nuint len, nuint* written)
    {
        Native.PushData(Self(context).sink, bytes, len);
        *written = len;
        return 0;
    }
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Destroy(nint context)
    {
        var self = Self(context);
        lock (self.sinkGate) Native.FreeSink(self.sink);
        self.Destroyed++;
        GCHandle.FromIntPtr(context).Free();
    }
    internal void Flow(ReadOnlySpan<byte> data)
    {
        lock (sinkGate)
        fixed (byte* p = data) Native.PushFlowControl(sink, p, (nuint)data.Length);
    }
    internal void Disconnect(DisconnectKind kind) => Errors.Check(Native.DisconnectSink(sink, kind));
    internal void State(ConnectionState state) => Native.NotifyState(sink, state);
    public void Dispose() => Channel.Dispose();
}
