using System.Runtime.CompilerServices;
using AllBlue.Endpoints;
using AllBlue.Interop;

namespace AllBlue;

public static partial class ALLBlue
{
    public static ALLBlueChannel Open(Endpoint endpoint) => Open(endpoint, retry: null);

    public static ALLBlueChannel Open(Endpoint endpoint, OpenRetry? retry = null, bool interactive = false,
        CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();
        using var control = new OpenControl(retry);
        return Open(endpoint, control, interactive, ct);
    }

    private static ALLBlueChannel Open(Endpoint endpoint, OpenControl control, bool interactive, CancellationToken ct)
    {
        using var registration = ct.Register(control.Cancel);
        using var scope = new OpenChannel();
        var channel = scope.Open(endpoint, control, interactive, ct);
        if (ct.IsCancellationRequested)
        {
            channel.Dispose();
            ct.ThrowIfCancellationRequested();
        }
        return channel;
    }

    public static ValueTask<ALLBlueChannel> OpenAsync(Endpoint endpoint, OpenOptions options, CancellationToken ct = default)
    {
        ArgumentNullException.ThrowIfNull(options);
        return OpenAsync(endpoint, ct, options.Retry, options.Interactive);
    }

    public static ValueTask<ALLBlueChannel> OpenAsync(Endpoint endpoint, CancellationToken ct) =>
        OpenAsync(endpoint, ct, retry: null);

    public static async ValueTask<ALLBlueChannel> OpenAsync(Endpoint endpoint, CancellationToken ct = default,
        OpenRetry? retry = null, bool interactive = false)
    {
        ct.ThrowIfCancellationRequested();
        using var control = new OpenControl(retry);
        return await Task.Run(() => Open(endpoint, control, interactive, ct), ct).ConfigureAwait(false);
    }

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
        => Discover(transport, filter, null, false, ct);

    public static IAsyncEnumerable<ALLBlueDevice> DiscoverAsync(Transport transport, bool interactive,
        Func<ALLBlueDevice, bool>? filter = null, CancellationToken ct = default)
        => Discover(transport, filter, null, interactive, ct);

    public static IAsyncEnumerable<ALLBlueDevice> DiscoverAsync(ClassicDiscoveryOptions options, CancellationToken ct = default)
        => Discover(Transport.Classic, null, options, false, ct);

    private static async IAsyncEnumerable<ALLBlueDevice> Discover(Transport transport, Func<ALLBlueDevice, bool>? filter,
        ClassicDiscoveryOptions? options, bool interactive, [EnumeratorCancellation] CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        using var bell = new DiscoveryEvents();
        using var registration = interactive
            ? await Task.Run(() => Discovery.Start(transport, bell, options, true), ct).ConfigureAwait(false)
            : Discovery.Start(transport, bell, options);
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
