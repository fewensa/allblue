using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

namespace AllBlue.Interop;

internal sealed class AccessoryWatcherHandle : SafeHandleZeroOrMinusOneIsInvalid
{
    internal AccessoryWatcherHandle(nint raw) : base(true) => SetHandle(raw);
    protected override bool ReleaseHandle()
    {
        Native.FreeAccessories(handle);
        return true;
    }
}

internal static unsafe partial class Native
{
    [LibraryImport("allblue", EntryPoint = "allblue_classic_show_accessory_picker")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int ShowAccessoryPicker(uint timeoutMs);

    [LibraryImport("allblue", EntryPoint = "allblue_classic_watch_accessories")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int WatchAccessories(out nint watcher);

    [LibraryImport("allblue", EntryPoint = "allblue_classic_accessory_next")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int NextAccessory(AccessoryWatcherHandle watcher, byte wait, out byte attached,
        out DeviceInfo* device);

    [LibraryImport("allblue", EntryPoint = "allblue_classic_accessory_stop")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void StopAccessories(AccessoryWatcherHandle watcher);

    [LibraryImport("allblue", EntryPoint = "allblue_classic_accessory_free")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void FreeAccessories(nint watcher);
}
