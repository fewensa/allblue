using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace AllBlue.Hid.Interop;

internal static unsafe partial class Native
{
    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_clear_read_buffer")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int ClearReadBuffer(SafeHidHandle device);
}
