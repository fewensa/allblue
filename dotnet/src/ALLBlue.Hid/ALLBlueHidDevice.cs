using System.Runtime.CompilerServices;
using AllBlue.Hid.Interop;
using AllBlue.Internal;

namespace AllBlue.Hid;

public sealed partial class ALLBlueHidDevice : IDisposable, IAsyncDisposable
{
    private readonly SafeHidHandle handle;
    private readonly CancellationTokenSource closed = new();
    internal ALLBlueHidDevice(nint value) => handle = new(value);

    public static IReadOnlyList<ALLBlueHidInfo> Devices(Func<ALLBlueHidInfo, bool>? filter = null) =>
        Discovery.Snapshot(filter);

    public static async IAsyncEnumerable<ALLBlueHidInfo> DiscoverAsync(Func<ALLBlueHidInfo, bool>? filter = null,
        [EnumeratorCancellation] CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();
        using var bell = new Doorbell();
        using var watcher = Discovery.Start(bell);
        using var cancellation = watcher.DrainOnCancellation(ct);
        while (true)
        {
            ct.ThrowIfCancellationRequested();
            if (Discovery.Next(watcher, ct) is { } info)
            {
                if (filter?.Invoke(info) != false) yield return info;
            }
            else await bell.WaitAsync(ct).ConfigureAwait(false);
        }
    }

    public static ALLBlueHidDevice Open(ALLBlueHidInfo info) => Open(info.Id);
    public static ALLBlueHidDevice Open(string idOrPath)
    {
        ValidateId(idOrPath);
        Errors.Check(Native.Open(idOrPath, out var device));
        return new(device);
    }
    private static void ValidateId(string idOrPath)
    {
        ArgumentException.ThrowIfNullOrEmpty(idOrPath);
        if (idOrPath.Contains('\0')) throw new ArgumentException("Embedded NUL in device ID.", nameof(idOrPath));
    }
    public static ValueTask<ALLBlueHidDevice> OpenAsync(ALLBlueHidInfo info, CancellationToken ct) =>
        new(Task.Run(() => Open(info), ct));
    public static ValueTask<ALLBlueHidDevice> OpenAsync(string idOrPath, CancellationToken ct) =>
        new(Task.Run(() => Open(idOrPath), ct));

    public async ValueTask WriteOutputReportAsync(byte reportId, ReadOnlyMemory<byte> payload, CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();
        HidWriteTicket ticket;
        try { ticket = HidWriteTicket.Prepare(handle); }
        catch (EntryPointNotFoundException)
        {
            // v0.2.5 standalone assets predate prepared output reports.
            await Task.Run(() => ReportIo.WriteLegacy(handle, reportId, payload.Span), ct).ConfigureAwait(false);
            return;
        }
        using (ticket)
        {
            var report = await Task.Run(() => ticket.Execute(reportId, payload.Span, null), ct).ConfigureAwait(false);
            if (report.Status != 0) Errors.Throw(report.Status, report.Diagnostic ?? $"HID error {report.Status}", ct);
        }
    }
    public ValueTask SendFeatureReportAsync(byte reportId, ReadOnlyMemory<byte> payload, CancellationToken ct = default)
        => new(Task.Run(() => ReportIo.SendFeature(handle, reportId, payload.Span), ct));
    public ValueTask<byte[]> GetFeatureReportAsync(byte reportId, int maxBytes, CancellationToken ct = default)
        => new(Task.Run(() => ReportIo.Feature(handle, reportId, maxBytes), ct));
    public ValueTask<HidInputReport> ReadInputReportAsync(int maxBytes, TimeSpan timeout, CancellationToken ct = default)
        => new(Task.Run(() => ReportIo.Read(handle, maxBytes, timeout, ct), ct));

    public async IAsyncEnumerable<HidInputReport> WatchInputReportsAsync([EnumeratorCancellation] CancellationToken ct = default)
    {
        using var stop = CancellationTokenSource.CreateLinkedTokenSource(ct, closed.Token);
        stop.Token.ThrowIfCancellationRequested();
        using var bell = new Doorbell();
        using var watcher = ReportIo.Watch(handle, bell);
        using var cancellation = watcher.DrainOnCancellation(stop.Token);
        var buffer = new byte[64];
        while (!closed.IsCancellationRequested)
        {
            ct.ThrowIfCancellationRequested();
            if (ReportIo.Next(watcher, ref buffer, stop.Token, out var ended) is { } report) yield return report;
            else if (ended) { ct.ThrowIfCancellationRequested(); yield break; }
            else
            {
                try { await bell.WaitAsync(stop.Token).ConfigureAwait(false); }
                catch (OperationCanceledException) when (closed.IsCancellationRequested && !ct.IsCancellationRequested) { yield break; }
            }
        }
    }

    public void ClearReadBuffer() => Errors.Check(Native.ClearReadBuffer(handle));

    public void Close()
    {
        try { handle.CloseDevice(); }
        finally { closed.Cancel(); }
    }
    public void Dispose() => Close();
    public ValueTask DisposeAsync() { Close(); return ValueTask.CompletedTask; }
}
