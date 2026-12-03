using AllBlue.Internal;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace AllBlue.Interop;

internal interface IStateObserver { void Changed(ConnectionState state); }

internal sealed class StateEvents : Doorbell, IStateObserver
{
    private readonly Queue<ConnectionState> states = new(256);
    internal bool Take(out ConnectionState state) { lock (states) return states.TryDequeue(out state); }

    public void Changed(ConnectionState state)
    {
        lock (states)
        {
            if (states.Count == 256) states.Dequeue();
            states.Enqueue(state);
        }
        Ring();
    }
}

internal unsafe struct DataChunk { internal byte* Bytes; internal nuint Count; }

internal abstract unsafe class InboundEvents<T, TResult> : EventQueue<T, TResult>, IStateObserver where T : unmanaged
{
    private volatile bool ended;
    internal bool Ended => ended;

    public void Changed(ConnectionState state)
    {
        if (state == ConnectionState.Disconnected) { ended = true; Ring(); }
    }
}

internal sealed unsafe class DataEvents : InboundEvents<DataChunk, ReadOnlyMemory<byte>>
{
    protected override void Store(ref DataChunk value, ref FieldWriter fields) =>
        value.Bytes = fields.Bytes(value.Bytes, value.Count);
    protected override ReadOnlyMemory<byte> Copy(DataChunk chunk) =>
        new ReadOnlySpan<byte>(chunk.Bytes, checked((int)chunk.Count)).ToArray();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    internal static void Received(byte* bytes, nuint count, nint context) =>
        ((DataEvents)GCHandle.FromIntPtr(context).Target!).Publish(new DataChunk { Bytes = bytes, Count = count });
}

internal unsafe struct PacketChunk
{
    internal byte* Bytes;
    internal nuint Count;
    internal PacketKind Kind;
    internal nint Service, Characteristic, RemoteIp;
    internal ushort RemotePort;
    internal nint Source;
}

internal sealed unsafe class PacketEvents : InboundEvents<PacketChunk, ALLBluePacket>
{
    protected override void Store(ref PacketChunk value, ref FieldWriter fields)
    {
        value.Bytes = fields.Bytes(value.Bytes, value.Count);
        value.RemoteIp = fields.Text(value.RemoteIp);
        value.Source = fields.Text(value.Source);
        value.Service = fields.Text(value.Service);
        value.Characteristic = fields.Text(value.Characteristic);
    }

    protected override ALLBluePacket Copy(PacketChunk packet) => new(
        new ReadOnlySpan<byte>(packet.Bytes, checked((int)packet.Count)).ToArray(),
        Marshal.PtrToStringUTF8(packet.Service), Marshal.PtrToStringUTF8(packet.Characteristic))
    {
        Kind = packet.Kind, RemoteIp = Marshal.PtrToStringUTF8(packet.RemoteIp),
        RemotePort = packet.RemoteIp == 0 ? null : packet.RemotePort, Source = Marshal.PtrToStringUTF8(packet.Source)
    };

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    internal static void Received(PacketChunk* packet, nint context) =>
        ((PacketEvents)GCHandle.FromIntPtr(context).Target!).Publish(*packet);
}

internal enum WatchKind { Data, Packets, State }

internal sealed unsafe class SafeWatcherHandle(SafeChannelHandle channel, Doorbell events) : SubscriptionHandle(events)
{
    private ulong stateId, dataId;
    private bool hasData;

    internal void Start(WatchKind kind)
    {
        bool held = false, hasState = false;
        try
        {
            channel.DangerousAddRef(ref held);
            Errors.Check(Native.WatchState(channel, &StateChanged, Context, out stateId));
            hasState = true;
            if (kind == WatchKind.Packets)
            {
                Errors.Check(Native.WatchPackets(channel, &PacketEvents.Received, Context, out dataId));
                hasData = true;
            }
            else if (kind == WatchKind.Data)
            {
                Errors.Check(Native.Watch(channel, &DataEvents.Received, Context, out dataId));
                hasData = true;
            }
            Attach(channel.DangerousGetHandle());
        }
        catch
        {
            if (hasState) Native.Unwatch(channel.DangerousGetHandle(), stateId);
            if (held) channel.DangerousRelease();
            Failed();
            throw;
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void StateChanged(ConnectionState state, nint context) =>
        ((IStateObserver)GCHandle.FromIntPtr(context).Target!).Changed(state);

    protected override void Drain(nint value)
    {
        if (hasData) Native.Unwatch(value, dataId);
        Native.Unwatch(value, stateId);
        channel.DangerousRelease();
    }
}
