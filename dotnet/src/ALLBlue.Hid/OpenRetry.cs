using AllBlue.Hid.Interop;

namespace AllBlue.Hid;

/// <summary>One deadline for device lookup, all open attempts and delays.</summary>
public sealed record HidOpenRetry(int MaxAttempts, TimeSpan Delay, TimeSpan Timeout);

public sealed partial class ALLBlueHidDevice
{
    public static ALLBlueHidDevice Open(ALLBlueHidInfo info, HidOpenRetry? retry, CancellationToken ct = default) =>
        Open(info.Id, retry, ct);

    public static ALLBlueHidDevice Open(string idOrPath, HidOpenRetry? retry, CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();
        if (retry is null) return Open(idOrPath);
        ValidateId(idOrPath);
        using var control = new OpenControl(retry);
        return OpenControlled(idOrPath, control, ct);
    }

    public static ValueTask<ALLBlueHidDevice> OpenAsync(ALLBlueHidInfo info, CancellationToken ct = default,
        HidOpenRetry? retry = null) => OpenAsync(info.Id, ct, retry);

    public static async ValueTask<ALLBlueHidDevice> OpenAsync(string idOrPath, CancellationToken ct = default,
        HidOpenRetry? retry = null)
    {
        ct.ThrowIfCancellationRequested();
        if (retry is null) return await OpenAsync(idOrPath, ct).ConfigureAwait(false);
        ValidateId(idOrPath);
        using var control = new OpenControl(retry);
        return await Task.Run(() => OpenControlled(idOrPath, control, ct), ct).ConfigureAwait(false);
    }

    private static ALLBlueHidDevice OpenControlled(string id, OpenControl control, CancellationToken ct)
    {
        using var registration = ct.Register(control.Cancel);
        Errors.Check(Native.OpenWithControl(id, control, out var raw), ct);
        var device = new ALLBlueHidDevice(raw);
        if (ct.IsCancellationRequested)
        {
            device.Dispose();
            ct.ThrowIfCancellationRequested();
        }
        return device;
    }
}
