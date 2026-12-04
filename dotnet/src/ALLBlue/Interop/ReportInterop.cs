using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using AllBlue.Exceptions;

namespace AllBlue.Interop;

[StructLayout(LayoutKind.Sequential)]
internal struct ReportInfo
{
    internal uint Size;
    internal WriteOutcome Outcome;
    internal WriteConfirmation Confirmation;
    internal int Status;
    internal nuint Confirmed, SubmittedUnknown, Unsubmitted;
    internal byte ObservesSubmission;
}

internal static unsafe partial class Native
{
    [LibraryImport("allblue", EntryPoint = "allblue_channel_write_report_v2")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Report(SafeChannelHandle channel, byte* bytes, nuint length, WriteMode mode,
        delegate* unmanaged[Cdecl]<nint, void> submitted, nint context, ref ReportInfo report);

    [LibraryImport("allblue", EntryPoint = "allblue_channel_cancel_writes")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int CancelWrites(SafeChannelHandle channel);
}

internal static unsafe class ReportInterop
{
    private sealed class Submission(Action callback)
    {
        internal readonly Action Callback = callback;
        internal Exception? Error;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Submitted(nint context)
    {
        var submission = (Submission)GCHandle.FromIntPtr(context).Target!;
        try { submission.Callback(); }
        catch (Exception ex) { submission.Error = ex; }
    }

    internal static WriteReport Write(SafeChannelHandle channel, ReadOnlySpan<byte> bytes, Action? callback, WriteMode mode, PreparedWrite? ticket = null)
    {
        var state = callback == null ? null : new Submission(callback);
        GCHandle pin = state == null ? default : GCHandle.Alloc(state);
        try
        {
            var report = new ReportInfo { Size = (uint)sizeof(ReportInfo) };
            fixed (byte* data = bytes)
            {
                delegate* unmanaged[Cdecl]<nint, void> submitted = state == null ? null : &Submitted;
                int status = ticket == null
                    ? Native.Report(channel, data, (nuint)bytes.Length, mode, submitted, GCHandle.ToIntPtr(pin), ref report)
                    : Native.PreparedReport(ticket, data, (nuint)bytes.Length, mode, submitted, GCHandle.ToIntPtr(pin), ref report);
                Errors.Check(status);
            }
            return new(report.Outcome, report.Confirmation, report.Confirmed,
                report.SubmittedUnknown == nuint.MaxValue ? null : report.SubmittedUnknown,
                report.Unsubmitted, report.ObservesSubmission != 0,
                report.Status == 0 ? null : (ErrorCode)report.Status,
                report.Status == 0 ? null : Marshal.PtrToStringUTF8(Native.LastError()), state?.Error);
        }
        finally { if (pin.IsAllocated) pin.Free(); }
    }
}
