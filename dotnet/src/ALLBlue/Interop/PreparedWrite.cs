using Microsoft.Win32.SafeHandles;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace AllBlue.Interop;

internal sealed class PreparedWrite : SafeHandleZeroOrMinusOneIsInvalid
{
    public PreparedWrite() : base(true) { }
    internal static PreparedWrite Reserve(SafeChannelHandle channel)
    {
        Errors.Check(Native.PrepareWrite(channel, out var ticket));
        return ticket;
    }

    protected override bool ReleaseHandle() { Native.FreePrepared(handle); return true; }
}

internal static unsafe partial class Native
{
    [LibraryImport("allblue", EntryPoint = "allblue_channel_prepare_write")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int PrepareWrite(SafeChannelHandle channel, out PreparedWrite ticket);

    [LibraryImport("allblue", EntryPoint = "allblue_prepared_write_report")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int PreparedReport(PreparedWrite ticket, byte* bytes, nuint length, WriteMode mode,
        delegate* unmanaged[Cdecl]<nint, void> submitted, nint context, ref ReportInfo report);

    [LibraryImport("allblue", EntryPoint = "allblue_prepared_write_free")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void FreePrepared(nint ticket);
}
