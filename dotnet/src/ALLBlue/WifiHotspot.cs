using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using AllBlue.Interop;
using AllBlue.Exceptions;
using Microsoft.Win32.SafeHandles;

namespace AllBlue;

public enum WifiHotspotState { Connected = 0, Unknown = 1, Lost = 2 }

public sealed class WifiHotspotSession : IDisposable
{
    internal sealed class Association(nint value) : SafeHandleZeroOrMinusOneIsInvalid(true)
    {
        internal void Initialize() => SetHandle(value);
        internal int Status { get; private set; }
        protected override bool ReleaseHandle() { Status = Native.WifiClose(handle); return Status == 0; }
    }

    private readonly Association association;
    public WifiHotspotInfo Info { get; }
    internal WifiHotspotSession(nint handle, WifiHotspotInfo info)
    {
        association = new(handle);
        association.Initialize();
        Info = info;
    }
    /// <summary>Observes the original association until cancelled, closed or lost.</summary>
    public IAsyncEnumerable<WifiHotspotState> WatchStateAsync(CancellationToken ct = default)
        => new CancellableWatch<WifiHotspotState>(ObserveState, ct);

    private WifiStateHandle? StartWatch()
    {
        if (association.IsClosed) return null;
        try
        {
            Errors.Check(Native.WifiWatchState(association, out var raw));
            return new WifiStateHandle(raw);
        }
        catch (ObjectDisposedException) when (association.IsClosed) { return null; }
        catch (EntryPointNotFoundException)
        {
            throw new ALLBlueException(ErrorCode.Unsupported, "Native hotspot state observation is unavailable");
        }
    }

    private async IAsyncEnumerable<WifiHotspotState> ObserveState([EnumeratorCancellation] CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        using var watch = StartWatch();
        if (watch is null) yield break;
        using var cancellation = ct.Register(() => Native.CancelWifiState(watch));
        while (true)
        {
            var result = await Task.Run(() =>
            {
                int status = Native.NextWifiState(watch, uint.MaxValue, out int state);
                if (status != (int)ErrorCode.Timeout) Errors.Check(status);
                return (status, state);
            }, ct).ConfigureAwait(false);
            ct.ThrowIfCancellationRequested();
            if (result.status == (int)ErrorCode.Timeout) continue;
            if (result.state < 0) yield break;
            yield return (WifiHotspotState)result.state;
        }
    }
    public void Close() { association.Dispose(); Errors.Check(association.Status); }
    public void Dispose() => Close();
}

public static unsafe class WifiHotspot
{
    private sealed class Result
    {
        internal readonly List<WifiAccessPoint> Points = [];
        internal WifiHotspotInfo? Info;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Point(AccessPoint* p, nint context)
    {
        var radio = *Native.PointRadio(p);
        ((Result)GCHandle.FromIntPtr(context).Target!).Points.Add(new(Marshal.PtrToStringUTF8(p->Ssid)!, p->Security) {
            Bssid = Marshal.PtrToStringUTF8(radio.Bssid), RssiDbm = radio.HasRssi == 0 ? null : radio.Rssi,
            FrequencyMhz = radio.Frequency == 0 ? null : radio.Frequency, Band = radio.Band,
            SeenTimestampMs = radio.HasTimestamp == 0 ? null : radio.Timestamp
        });
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Info(HotspotInfo* p, nint context)
    {
        var radio = *Native.InfoRadio(p);
        ((Result)GCHandle.FromIntPtr(context).Target!).Info = new(Marshal.PtrToStringUTF8(p->Ssid)!,
            p->Prefix, Marshal.PtrToStringUTF8(p->Gateway), p->Bind.Copy()) {
            Bssid = Marshal.PtrToStringUTF8(radio.Bssid), RssiDbm = radio.HasRssi == 0 ? null : radio.Rssi,
            FrequencyMhz = radio.Frequency == 0 ? null : radio.Frequency, Band = radio.Band,
            SeenTimestampMs = radio.HasTimestamp == 0 ? null : radio.Timestamp
        };
    }

    public static IReadOnlyList<WifiAccessPoint> ScanAccessPoints(TimeSpan timeout)
    {
        var result = new Result();
        var context = GCHandle.Alloc(result);
        try { Errors.Check(Native.WifiScan(OpenChannel.TimeoutMs(timeout), &Point, GCHandle.ToIntPtr(context))); }
        finally { context.Free(); }
        return result.Points;
    }
    public static WifiHotspotInfo? CurrentNetwork()
    {
        var result = new Result();
        var context = GCHandle.Alloc(result);
        try { Errors.Check(Native.WifiCurrent(&Info, GCHandle.ToIntPtr(context))); }
        finally { context.Free(); }
        return result.Info;
    }
    public static WifiHotspotSession Connect(WifiHotspotConfig config) => Connect(config, default);

    public static WifiHotspotSession Connect(WifiHotspotConfig config, CancellationToken cancellationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        if (config.Security == WifiSecurity.Unsupported)
            throw new ALLBlueException(ErrorCode.Unsupported, "Unsupported Wi-Fi security");
        using var scope = new OpenChannel();
        var options = scope.Hotspot(config);
        var result = new Result();
        var context = GCHandle.Alloc(result);
        try
        {
            options.Cancellation = cancellationToken.CanBeCanceled ? Native.NewCancellation() : 0;
            using var registration = cancellationToken.Register(static token => Native.WifiCancel((nint)token!), options.Cancellation);
            int status = Native.WifiConnect(&options, &Info, GCHandle.ToIntPtr(context), out var session);
            // Older native libraries report a cancelled join as disconnected.
            if (status == (int)ErrorCode.Disconnected && cancellationToken.IsCancellationRequested)
                status = (int)ErrorCode.Cancelled;
            Errors.Check(status, cancellationToken);
            if (cancellationToken.IsCancellationRequested || session == 0 || result.Info is null)
            {
                if (session != 0) Native.WifiClose(session);
                cancellationToken.ThrowIfCancellationRequested();
                throw new ALLBlueException(ErrorCode.Internal, "Missing Wi-Fi session information");
            }
            return new(session, result.Info);
        }
        finally { Native.FreeCancellation(options.Cancellation); context.Free(); }
    }
}
