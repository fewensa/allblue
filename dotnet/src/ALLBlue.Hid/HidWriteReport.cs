using AllBlue.Hid.Interop;

namespace AllBlue.Hid;

public enum HidWriteOutcome { Success, Failure, Cancelled }
public enum HidWriteConfirmation { DriverAccepted, OsAccepted }

/// <summary>Progress of one output report. All byte counts exclude its report ID.</summary>
public sealed record HidWriteReport(HidWriteOutcome Outcome, HidWriteConfirmation Confirmation, nuint ConfirmedBytes,
    nuint? SubmittedUnknownBytes, nuint UnsubmittedBytes, bool ObservesSubmission, int Status,
    string? Diagnostic, Exception? CallbackError);

public sealed partial class ALLBlueHidDevice
{
    public HidWriteReport WriteReport(byte reportId, ReadOnlySpan<byte> payload, Action? onSubmitted = null)
    {
        using var ticket = HidWriteTicket.Prepare(handle);
        return ticket.Execute(reportId, payload, onSubmitted);
    }

    public async ValueTask<HidWriteReport> WriteReportAsync(byte reportId, ReadOnlyMemory<byte> payload,
        Action? onSubmitted = null, CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();
        using var ticket = HidWriteTicket.Prepare(handle);
        return await Task.Run(() => ticket.Execute(reportId, payload.Span, onSubmitted), ct).ConfigureAwait(false);
    }

    public void CancelWrites() => Errors.Check(Native.CancelWrites(handle));
}
