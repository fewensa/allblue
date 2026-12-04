using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace AllBlue.Interop;

[StructLayout(LayoutKind.Sequential)]
internal struct MtuInfo
{
    internal uint AttMtu, MaxWritePayload, PeerLimit, EffectivePayload;
    private static uint? Optional(uint value) => value == 0 ? null : value;
    internal readonly BleMtu Copy() => new(Optional(AttMtu), Optional(MaxWritePayload),
        Optional(PeerLimit), Optional(EffectivePayload));
}

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct ProfileInfo
{
    internal fixed byte Service[37], Write[37], Notify[37], Flow[37];
    internal int WithResponse;
    internal WriteMode Mode;
    private static string? Uuid(byte* text)
    {
        var bytes = new ReadOnlySpan<byte>(text, 37);
        int length = bytes.IndexOf((byte)0);
        return length == 0 ? null : Encoding.ASCII.GetString(bytes[..length]);
    }
    internal BleProfileInfo Copy()
    {
        fixed (byte* s = Service, w = Write, n = Notify, f = Flow)
            return new(Uuid(s)!, Uuid(w)!, Uuid(n), Uuid(f), WithResponse != 0, Mode);
    }
}

internal static unsafe partial class Native
{
    [LibraryImport("allblue", EntryPoint = "allblue_ble_adapter_state")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int AdapterState(out BleAdapterState state);

    [LibraryImport("allblue", EntryPoint = "allblue_ble_mtu")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Mtu(SafeChannelHandle ch, out MtuInfo mtu);

    [LibraryImport("allblue", EntryPoint = "allblue_ble_profile_info")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Profile(SafeChannelHandle ch, out ProfileInfo profile);

    [LibraryImport("allblue", EntryPoint = "allblue_ble_read_characteristic")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int ReadCharacteristic(SafeChannelHandle ch, nint service, nint characteristic, byte* buffer, nuint capacity, uint timeout, out nuint length);

    [LibraryImport("allblue", EntryPoint = "allblue_ble_watch_adapter_state")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int WatchAdapter(out nint watcher);

    [LibraryImport("allblue", EntryPoint = "allblue_ble_watch_mtu")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int WatchMtu(SafeChannelHandle ch, out nint watcher);

    [LibraryImport("allblue", EntryPoint = "allblue_ble_adapter_state_next")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int NextAdapter(BleObserverHandle watcher, uint timeout, out BleAdapterState state);

    [LibraryImport("allblue", EntryPoint = "allblue_ble_mtu_next")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int NextMtu(BleObserverHandle watcher, uint timeout, out MtuInfo mtu);

    [LibraryImport("allblue", EntryPoint = "allblue_ble_observer_cancel")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void CancelObserver(BleObserverHandle watcher);

    [LibraryImport("allblue", EntryPoint = "allblue_ble_observer_free")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void FreeObserver(nint watcher);
}
