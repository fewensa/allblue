using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

namespace AllBlue.Hid.Interop;

internal sealed class DiscoveryStateHandle : SafeHandleZeroOrMinusOneIsInvalid
{
    internal DiscoveryStateHandle(nint raw) : base(true) => SetHandle(raw);
    protected override bool ReleaseHandle()
    {
        Native.FreeDiscoveryState(handle);
        return true;
    }
}

internal static partial class Native
{
    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_is_discovering")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int IsDiscovering(out byte state);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_watch_discovery_state")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int WatchDiscoveryState(out nint watcher);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_discovery_state_next")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int NextDiscoveryState(DiscoveryStateHandle watcher, byte wait, out int state);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_discovery_state_stop")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void StopDiscoveryState(DiscoveryStateHandle watcher);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_discovery_state_free")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void FreeDiscoveryState(nint watcher);
}
