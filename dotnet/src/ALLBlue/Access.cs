using AllBlue.Endpoints;
using AllBlue.Interop;
using Microsoft.Win32.SafeHandles;

namespace AllBlue;

public enum AccessStatus
{
    Ready, PermissionNeeded, SelectionNeeded, PairingNeeded, PoweredOff, Denied, Unsupported,
    RequiresOperation, Unknown, Cancelled, Timeout, MissingConfiguration, Unavailable
}

public enum AccessOperation { Discover = 1, Open, Select, Pair, LocalNetwork = 5 }

public sealed class AccessRequest
{
    private AccessRequest(AccessOperation operation, Transport transport, Endpoint? endpoint)
        => (Operation, Transport, Endpoint) = (operation, transport, endpoint);

    public AccessOperation Operation { get; }
    public Transport Transport { get; }
    public Endpoint? Endpoint { get; }
    internal PairingHandler? Handler { get; private init; }

    public static AccessRequest Discover(Transport transport = Transport.All)
        => new(AccessOperation.Discover, transport, null);

    /// <summary>Check or request host Local Network access without a device target.</summary>
    public static AccessRequest LocalNetwork()
        => new(AccessOperation.LocalNetwork, Transport.All, null);

    public static AccessRequest Open(Endpoint endpoint) => Target(AccessOperation.Open, endpoint);
    public static AccessRequest Select(Endpoint template) => Target(AccessOperation.Select, template);
    public static AccessRequest Pair(ClassicEndpoint endpoint) => Target(AccessOperation.Pair, endpoint);

    /// <summary>Handle scoped prompts for this interactive pairing request.</summary>
    public static AccessRequest Pair(ClassicEndpoint endpoint, PairingHandler handler)
    {
        ArgumentNullException.ThrowIfNull(endpoint);
        ArgumentNullException.ThrowIfNull(handler);
        return new(AccessOperation.Pair, Transport.All, endpoint) { Handler = handler };
    }

    private static AccessRequest Target(AccessOperation operation, Endpoint endpoint)
    {
        ArgumentNullException.ThrowIfNull(endpoint);
        return new(operation, Transport.All, endpoint);
    }
}

public sealed record AccessResult(AccessStatus Status, Endpoint? Endpoint = null) : IDisposable
{
    public string? Message { get; init; }
    internal SafeFileHandle? Descriptor { get; init; }

    /// <summary>Release any owned descriptor after opening the prepared endpoint.</summary>
    public void Dispose() => Descriptor?.Dispose();
}

public static partial class ALLBlue
{
    /// <summary>Read readiness without prompting, selecting or pairing.</summary>
    public static AccessResult AccessStatus(AccessRequest request, TimeSpan? timeout = null, CancellationToken ct = default)
        => AccessInterop.Evaluate(request, false, timeout, ct);

    /// <summary>Permit platform interaction for this specific request.</summary>
    public static AccessResult RequestAccess(AccessRequest request, TimeSpan? timeout = null, CancellationToken ct = default)
        => request?.Handler is { } handler
            ? PairingInterop.RunAsync(request, handler, timeout, ct).GetAwaiter().GetResult()
            : AccessInterop.Evaluate(request!, true, timeout, ct);

    public static ValueTask<AccessResult> AccessStatusAsync(AccessRequest request, TimeSpan? timeout = null,
        CancellationToken ct = default)
        => new(Task.Run(() => AccessStatus(request, timeout, ct)));

    public static ValueTask<AccessResult> RequestAccessAsync(AccessRequest request, TimeSpan? timeout = null,
        CancellationToken ct = default)
        => request?.Handler is { } handler
            ? new(PairingInterop.RunAsync(request, handler, timeout, ct))
            : new(Task.Run(() => RequestAccess(request!, timeout, ct)));
}
