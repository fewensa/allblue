using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace AllBlue.Interop;

internal static unsafe partial class Native
{
    [LibraryImport("allblue", EntryPoint = "allblue_process_network_acquire")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int ProcessNetworkAcquire(BindingOptions* binding, out nint lease);

    [LibraryImport("allblue", EntryPoint = "allblue_process_network_acquire_wifi")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int ProcessNetworkAcquireWifi(HotspotOptions* config, byte interactive, out nint lease);

    [LibraryImport("allblue", EntryPoint = "allblue_process_network_release")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int ProcessNetworkRelease(nint lease);

    [LibraryImport("allblue", EntryPoint = "allblue_process_network_free")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void ProcessNetworkFree(nint lease);
}
