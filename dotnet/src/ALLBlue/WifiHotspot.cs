using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using AllBlue.Interop;
using AllBlue.Exceptions;
using Microsoft.Win32.SafeHandles;

namespace AllBlue;

public sealed class WifiHotspotSession : IDisposable
{
    private sealed class Association(nint value) : SafeHandleZeroOrMinusOneIsInvalid(true)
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
        var options = new HotspotOptions { Size = (uint)sizeof(HotspotOptions), Ssid = scope.Text(config.Ssid),
            Prefix = (byte)(config.Match == SsidMatch.Prefix ? 1 : 0), Persistent = (byte)(config.JoinOnce ? 0 : 1),
            Security = config.Security, Passphrase = scope.Text(config.Passphrase), Timeout = OpenChannel.TimeoutMs(config.Timeout) };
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
            return new(session, result.Info!);
        }
        finally { Native.FreeCancellation(options.Cancellation); context.Free(); }
    }
}
