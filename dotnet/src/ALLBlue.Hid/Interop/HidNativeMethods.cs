using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace AllBlue.Hid.Interop;

internal static unsafe partial class Native
{
    static Native()
    {
        global::ALLBlue.Resolver.NativeResolver.Register("allblue_hid");
    }

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_last_error_message")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial nint LastError();

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_devices")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Devices(nint filter, nint context, out HidInfo* list, out nuint count);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_devices_free")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void DevicesFree(HidInfo* list, nuint count);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_discover_watcher_open")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int DiscoveryWatcherOpen(nuint capacity, delegate* unmanaged[Cdecl]<nint, void> notify,
        nint context, out nint watcher);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_discover_watcher_try_next")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int DiscoveryWatcherNext(SafeDiscovererHandle watcher, out HidInfo* info);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_discover_watcher_close")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void DiscoveryWatcherClose(nint watcher);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_open", StringMarshalling = StringMarshalling.Utf8)]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Open(string id, out nint device);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_open_custom")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int OpenCustom(HidDriver* driver, out nint device);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_input_sink_push")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Push(nint sink, byte id, byte* bytes, nuint length);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_input_sink_free")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void FreeSink(nint sink);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_close")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Close(nint device);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_free")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void Free(nint device);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_write_output_report")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Write(SafeHidHandle device, byte id, byte* bytes, nuint length, out nuint written);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_read_input_report")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Read(SafeHidHandle device, out byte id, byte* bytes, nuint capacity, long timeout, out nuint count);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_send_feature_report")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int SendFeature(SafeHidHandle device, byte id, byte* bytes, nuint length);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_get_feature_report")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int GetFeature(SafeHidHandle device, byte id, byte* bytes, nuint capacity, out nuint count);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_watcher_open")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Watch(SafeHidHandle device, nuint capacity, delegate* unmanaged[Cdecl]<nint, void> bell, nint context, out nint watcher);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_watcher_try_read")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int WatchRead(SafeReportWatcher watcher, out byte id, byte* buffer, nuint capacity, out nuint count);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_watcher_close")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void WatchClose(nint watcher);
}
