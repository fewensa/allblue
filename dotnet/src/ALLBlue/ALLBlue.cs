using System.Runtime.CompilerServices;
using AllBlue.Endpoints;
using AllBlue.Interop;

namespace AllBlue;

public static partial class ALLBlue
{
    public static ALLBlueChannel Open(Endpoint endpoint)
    {
        using var scope = new OpenChannel();
        return scope.Open(endpoint);
    }
    public static ValueTask<ALLBlueChannel> OpenAsync(Endpoint endpoint, CancellationToken ct = default)
        => new(Task.Run(() => Open(endpoint), ct));

    public static IReadOnlyList<ALLBlueDevice> Devices(Transport transport = Transport.All,
        Func<ALLBlueDevice, bool>? filter = null) => Discovery.Snapshot(transport, filter);

    public static ValueTask<IReadOnlyList<ALLBlueDevice>> DevicesAsync(Transport transport = Transport.All,
        Func<ALLBlueDevice, bool>? filter = null, CancellationToken ct = default)
        => new(Task.Run(() => Devices(transport, filter), ct));

    public static async IAsyncEnumerable<ALLBlueDevice> DiscoverAsync(NetDiscoveryOptions options,
        [EnumeratorCancellation] CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();
        using var events = new NetEvents();
        SafeDiscovererHandle registration;
        using (var scope = new OpenChannel()) registration = scope.DiscoverNet(options, events);
        using (registration)
        using (registration.DrainOnCancellation(ct))
        {
            while (true)
            {
                ct.ThrowIfCancellationRequested();
                if (events.Take(out var device)) yield return device;
                else await events.WaitAsync(ct).ConfigureAwait(false);
            }
        }
    }

    public static IAsyncEnumerable<ALLBlueDevice> DiscoverAsync(Transport transport = Transport.All,
        Func<ALLBlueDevice, bool>? filter = null, CancellationToken ct = default)
        => Discover(transport, filter, null, ct);

    public static IAsyncEnumerable<ALLBlueDevice> DiscoverAsync(ClassicDiscoveryOptions options, CancellationToken ct = default)
        => Discover(Transport.Classic, null, options, ct);

    private static async IAsyncEnumerable<ALLBlueDevice> Discover(Transport transport, Func<ALLBlueDevice, bool>? filter,
        ClassicDiscoveryOptions? options, [EnumeratorCancellation] CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        using var bell = new DiscoveryEvents();
        using var registration = Discovery.Start(transport, bell, options);
        using var cancellation = registration.DrainOnCancellation(ct);
        while (true)
        {
            ct.ThrowIfCancellationRequested();
            if (bell.Take(out var item))
            {
                if (filter?.Invoke(item) != false) yield return item;
            }
            else if (bell.Ended) yield break;
            else await bell.WaitAsync(ct).ConfigureAwait(false);
        }
    }
}
