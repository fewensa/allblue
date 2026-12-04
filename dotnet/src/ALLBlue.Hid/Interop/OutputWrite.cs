using Microsoft.Win32.SafeHandles;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace AllBlue.Hid.Interop;

[StructLayout(LayoutKind.Sequential)]
internal struct OutputReportInfo
{
    internal uint Size;
    internal HidWriteOutcome Outcome;
    internal HidWriteConfirmation Confirmation;
    internal int Status;
    internal nuint Confirmed, SubmittedUnknown, Unsubmitted;
    internal byte ObservesSubmission;
}

internal sealed unsafe class HidWriteTicket : SafeHandleZeroOrMinusOneIsInvalid
{
    public HidWriteTicket() : base(true) { }

    internal static HidWriteTicket Prepare(SafeHidHandle device)
    {
        Errors.Check(Native.PrepareWrite(device, out var ticket));
        return ticket;
    }

    private sealed class Submission(Action callback)
    {
        internal readonly Action Callback = callback;
        internal Exception? Error;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Submitted(nint context)
    {
        var state = (Submission)GCHandle.FromIntPtr(context).Target!;
        try { state.Callback(); }
        catch (Exception ex) { state.Error = ex; }
    }

    internal HidWriteReport Execute(byte reportId, ReadOnlySpan<byte> payload, Action? onSubmitted)
    {
        var state = onSubmitted == null ? null : new Submission(onSubmitted);
        var pin = state == null ? default : GCHandle.Alloc(state);
        try
        {
            var info = new OutputReportInfo { Size = (uint)sizeof(OutputReportInfo) };
            fixed (byte* data = payload)
                Errors.Check(Native.WriteReport(this, reportId, data, (nuint)payload.Length,
                    state == null ? null : &Submitted, GCHandle.ToIntPtr(pin), ref info));
            return new(info.Outcome, info.Confirmation, info.Confirmed,
                info.SubmittedUnknown == nuint.MaxValue ? null : info.SubmittedUnknown,
                info.Unsubmitted, info.ObservesSubmission != 0, info.Status,
                info.Status == 0 ? null : Marshal.PtrToStringUTF8(Native.LastError()), state?.Error);
        }
        finally { if (pin.IsAllocated) pin.Free(); }
    }

    protected override bool ReleaseHandle() { Native.FreeWrite(handle); return true; }
}

internal static unsafe partial class Native
{
    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_prepare_output_write")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int PrepareWrite(SafeHidHandle device, out HidWriteTicket ticket);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_prepared_output_write_report")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int WriteReport(HidWriteTicket ticket, byte id, byte* bytes, nuint len,
        delegate* unmanaged[Cdecl]<nint, void> submitted, nint context, ref OutputReportInfo report);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_prepared_write_free")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void FreeWrite(nint ticket);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_cancel_writes")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int CancelWrites(SafeHidHandle device);
}
