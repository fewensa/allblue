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

internal sealed unsafe class DataEvents : EventQueue<DataChunk, ReadOnlyMemory<byte>>, IStateObserver
{
    private volatile bool ended;
    internal bool Ended => ended;

    protected override void Store(ref DataChunk value, ref FieldWriter fields) =>
        value.Bytes = fields.Bytes(value.Bytes, value.Count);
    protected override ReadOnlyMemory<byte> Copy(DataChunk chunk) =>
        new ReadOnlySpan<byte>(chunk.Bytes, checked((int)chunk.Count)).ToArray();

    public void Changed(ConnectionState state)
    {
        if (state == ConnectionState.Disconnected) { ended = true; Ring(); }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    internal static void Received(byte* bytes, nuint count, nint context) =>
        ((DataEvents)GCHandle.FromIntPtr(context).Target!).Publish(new DataChunk { Bytes = bytes, Count = count });
}

internal sealed unsafe class SafeWatcherHandle(SafeChannelHandle channel, Doorbell events) : SubscriptionHandle(events)
{
    private ulong stateId, dataId;
    private bool hasData;

    internal void Start(bool data)
    {
        bool held = false, hasState = false;
        try
        {
            channel.DangerousAddRef(ref held);
            Errors.Check(Native.WatchState(channel, &StateChanged, Context, out stateId));
            hasState = true;
            if (data)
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
