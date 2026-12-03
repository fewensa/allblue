using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace AllBlue.Interop;

internal static unsafe partial class Native
{
    static Native()
    {
        global::ALLBlue.Resolver.NativeResolver.Register("allblue");
        if (AbiVersion() != 1) throw new BadImageFormatException("Unsupported ALLBlue ABI.");
    }

    [LibraryImport("allblue", EntryPoint = "allblue_discover_classic")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int DiscoverClassic(byte cached, delegate* unmanaged[Cdecl]<nint, void> complete, nint filter, delegate* unmanaged[Cdecl]<DeviceInfo*, nint, void> notify, nint context, out nint discoverer);

    [LibraryImport("allblue", EntryPoint = "allblue_ble_write_characteristic")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int WriteCharacteristic(SafeChannelHandle channel, nint characteristic, int response, WriteMode mode, byte* data, nuint count);

    [LibraryImport("allblue", EntryPoint = "allblue_channel_terminal_error")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int TerminalError(SafeChannelHandle channel);

    [LibraryImport("allblue", EntryPoint = "allblue_abi_version")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial uint AbiVersion();

    [LibraryImport("allblue", EntryPoint = "allblue_last_error_message")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial nint LastError();

    [LibraryImport("allblue", EntryPoint = "allblue_devices")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Devices(Transport transport, nint filter, nint context, out DeviceInfo* list, out nuint count);

    [LibraryImport("allblue", EntryPoint = "allblue_devices_free")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void DevicesFree(DeviceInfo* list, nuint count);

    [LibraryImport("allblue", EntryPoint = "allblue_discover")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Discover(Transport transport, nint filter, delegate* unmanaged[Cdecl]<DeviceInfo*, nint, void> notify,
        nint context, out nint discoverer);

    [LibraryImport("allblue", EntryPoint = "allblue_discover_stop")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void DiscoverStop(nint discoverer);

    [LibraryImport("allblue", EntryPoint = "allblue_open_ble")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int OpenBle(BleOptions* options, out nint channel);

    [LibraryImport("allblue", EntryPoint = "allblue_open_classic")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int OpenClassic(ClassicOptions* options, out nint channel);

    [LibraryImport("allblue", EntryPoint = "allblue_open_usb")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int OpenUsb(UsbOptions* options, out nint channel);

    [LibraryImport("allblue", EntryPoint = "allblue_open_serial")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int OpenSerial(SerialOptions* options, out nint channel);

    [LibraryImport("allblue", EntryPoint = "allblue_open_custom")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int OpenCustom(DriverTable* driver, nuint capacity, WriteMode mode, out nint channel);

    [LibraryImport("allblue", EntryPoint = "allblue_custom_sink_push_data")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void PushData(nint sink, byte* bytes, nuint length);

    [LibraryImport("allblue", EntryPoint = "allblue_custom_sink_push_flow_control")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void PushFlowControl(nint sink, byte* bytes, nuint length);

    [LibraryImport("allblue", EntryPoint = "allblue_custom_sink_notify_state")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void NotifyState(nint sink, ConnectionState state);

    [LibraryImport("allblue", EntryPoint = "allblue_custom_sink_free")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void FreeSink(nint sink);

    [LibraryImport("allblue", EntryPoint = "allblue_channel_write")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Write(SafeChannelHandle channel, byte* data, nuint length, WriteMode mode);

    [LibraryImport("allblue", EntryPoint = "allblue_channel_read")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Read(SafeChannelHandle channel, byte* data, nuint length, uint timeout, out nuint count);

    [LibraryImport("allblue", EntryPoint = "allblue_channel_read_exact")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int ReadExact(SafeChannelHandle channel, byte* data, nuint length, uint timeout);

    [LibraryImport("allblue", EntryPoint = "allblue_channel_try_read")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int TryRead(SafeChannelHandle channel, byte* data, nuint length, out nuint count);

    [LibraryImport("allblue", EntryPoint = "allblue_channel_clear_read_buffer")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Clear(SafeChannelHandle channel);

    [LibraryImport("allblue", EntryPoint = "allblue_channel_state")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial ConnectionState State(SafeChannelHandle channel);

    [LibraryImport("allblue", EntryPoint = "allblue_channel_max_packet_size")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial nuint MaxPacketSize(SafeChannelHandle channel);

    [LibraryImport("allblue", EntryPoint = "allblue_channel_set_custom_flow")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int SetFlow(SafeChannelHandle channel, FlowOptions* flow);

    [LibraryImport("allblue", EntryPoint = "allblue_channel_close")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Close(nint channel);

    [LibraryImport("allblue", EntryPoint = "allblue_channel_free")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void Free(nint channel);

    [LibraryImport("allblue", EntryPoint = "allblue_channel_watch_state")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int WatchState(SafeChannelHandle channel, delegate* unmanaged[Cdecl]<ConnectionState, nint, void> callback, nint context, out ulong id);

    [LibraryImport("allblue", EntryPoint = "allblue_channel_unwatch")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Unwatch(nint channel, ulong id);

    [LibraryImport("allblue", EntryPoint = "allblue_channel_watch_packet_details")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int WatchPackets(SafeChannelHandle channel,
        delegate* unmanaged[Cdecl]<PacketChunk*, nint, void> callback, nint context, out ulong id);

    [LibraryImport("allblue", EntryPoint = "allblue_channel_watch")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Watch(SafeChannelHandle channel, delegate* unmanaged[Cdecl]<byte*, nuint, nint, void> callback,
        nint context, out ulong id);
}
