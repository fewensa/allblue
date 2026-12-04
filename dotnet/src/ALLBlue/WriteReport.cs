using AllBlue.Exceptions;
using AllBlue.Interop;

namespace AllBlue;

public enum WriteOutcome { Success, Failure, Cancelled }
public enum WriteConfirmation { DriverAccepted, OsAccepted, PeerAcknowledged }

public readonly record struct BleWriteTarget(string? CharacteristicUuid = null, bool? WithResponse = null);

public sealed record WriteReport(WriteOutcome Outcome, WriteConfirmation Confirmation, nuint ConfirmedBytes,
    nuint? SubmittedUnknownBytes, nuint UnsubmittedBytes, bool ObservesSubmission, ErrorCode? Error,
    string? Diagnostic, Exception? CallbackError);

public sealed partial class ALLBlueChannel
{
    /// <summary>Return observable progress, including on operational failure or cancellation.</summary>
    public WriteReport WriteReport(ReadOnlySpan<byte> bytes, Action? onSubmitted = null, WriteMode mode = WriteMode.Default)
        => ReportInterop.Write(handle, bytes, onSubmitted, mode);

    public WriteReport WriteReport(ReadOnlySpan<byte> bytes, BleWriteTarget target,
        Action? onSubmitted = null, WriteMode mode = WriteMode.Default)
    {
        using var ticket = PreparedWrite.Reserve(handle);
        return ReportInterop.Write(handle, bytes, onSubmitted, mode, ticket, target);
    }

    public ValueTask<WriteReport> WriteReportAsync(ReadOnlyMemory<byte> bytes, Action? onSubmitted = null,
        WriteMode mode = WriteMode.Default, CancellationToken ct = default)
        => WriteReportCoreAsync(bytes, null, onSubmitted, mode, ct);

    public ValueTask<WriteReport> WriteReportAsync(ReadOnlyMemory<byte> bytes, BleWriteTarget target,
        Action? onSubmitted = null, WriteMode mode = WriteMode.Default, CancellationToken ct = default)
        => WriteReportCoreAsync(bytes, target, onSubmitted, mode, ct);

    private async ValueTask<WriteReport> WriteReportCoreAsync(ReadOnlyMemory<byte> bytes, BleWriteTarget? target,
        Action? onSubmitted, WriteMode mode, CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        using var ticket = PreparedWrite.Reserve(handle);
        return await Task.Run(() => ReportInterop.Write(handle, bytes.Span, onSubmitted, mode, ticket, target), ct)
            .ConfigureAwait(false);
    }

    public void CancelWrites() => Errors.Check(Native.CancelWrites(handle));
}
