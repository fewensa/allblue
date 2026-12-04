using AllBlue.Exceptions;
using AllBlue.Interop;

namespace AllBlue;

/// <summary>Lease for the process default used by new unbound sockets and DNS.</summary>
public sealed class ProcessNetworkBinding : IDisposable
{
    private readonly object gate = new();
    private nint lease;

    private ProcessNetworkBinding(nint lease)
    {
        if (lease == 0) throw new ALLBlueException(ErrorCode.Internal, "Missing process network lease");
        this.lease = lease;
    }

    public static unsafe ProcessNetworkBinding Acquire(NetworkBinding binding)
    {
        ArgumentNullException.ThrowIfNull(binding);
        using var scope = new OpenChannel();
        var raw = scope.Binding(binding);
        try
        {
            Errors.Check(Native.ProcessNetworkAcquire(&raw, out nint lease));
            return new(lease);
        }
        catch (EntryPointNotFoundException e) { throw Unsupported(e); }
    }

    public static unsafe ProcessNetworkBinding Acquire(WifiHotspotConfig wifi, bool interactive = false)
    {
        ArgumentNullException.ThrowIfNull(wifi);
        using var scope = new OpenChannel();
        var raw = scope.Hotspot(wifi);
        try
        {
            Errors.Check(Native.ProcessNetworkAcquireWifi(&raw, (byte)(interactive ? 1 : 0), out nint lease));
            return new(lease);
        }
        catch (EntryPointNotFoundException e) { throw Unsupported(e); }
    }

    private static ALLBlueException Unsupported(EntryPointNotFoundException e) =>
        new(ErrorCode.Unsupported, e.Message);

    /// <summary>A failed restoration leaves the lease available for a retry.</summary>
    public void Close()
    {
        lock (gate)
        {
            if (lease == 0) return;
            Errors.Check(Native.ProcessNetworkRelease(lease));
            lease = 0;
            GC.SuppressFinalize(this);
        }
    }

    public void Dispose() => Close();

    ~ProcessNetworkBinding()
    {
        if (lease != 0) Native.ProcessNetworkFree(lease);
    }
}
