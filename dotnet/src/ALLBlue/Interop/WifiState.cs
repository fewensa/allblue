using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

namespace AllBlue.Interop;

internal sealed class WifiStateHandle : SafeHandleZeroOrMinusOneIsInvalid
{
    internal WifiStateHandle(nint raw) : base(true) => SetHandle(raw);
    protected override bool ReleaseHandle()
    {
        Native.FreeWifiState(handle);
        return true;
    }
}

internal static partial class Native
{
    [LibraryImport("allblue", EntryPoint = "allblue_wifi_session_watch_state")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int WifiWatchState(WifiHotspotSession.Association session, out nint watcher);

    [LibraryImport("allblue", EntryPoint = "allblue_wifi_state_next")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int NextWifiState(WifiStateHandle watcher, uint timeout, out int state);

    [LibraryImport("allblue", EntryPoint = "allblue_wifi_state_cancel")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void CancelWifiState(WifiStateHandle watcher);

    [LibraryImport("allblue", EntryPoint = "allblue_wifi_state_free")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void FreeWifiState(nint watcher);
}
