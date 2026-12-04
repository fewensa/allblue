using System.Diagnostics;
using System.Threading.Channels;
using AllBlue;
using AllBlue.Exceptions;
using AllBlue.Hid;

string? name = null;
Fixture? fixture = null;
var assertions = 0;
foreach (string line in File.ReadLines(args[1]))
{
    var fields = line.Split(' ');
    switch (fields[0])
    {
        case "CASE":
            if (fixture != null) throw new InvalidDataException("Nested case");
            name = fields[1];
            fixture = new Fixture();
            assertions = 0;
            break;
        case "END_CASE":
            await fixture!.Finish();
            fixture = null;
            Console.WriteLine($"CONTRACT_PASS {args[0]} {name} {assertions}");
            break;
        default:
            try { await fixture!.Execute(fields[0], fields[1..]); }
            catch (Exception ex) { throw new Exception($"{name}: {line}", ex); }
            if (fields[0].StartsWith("ASSERT_", StringComparison.Ordinal)) assertions++;
            break;
    }
}
if (fixture != null) throw new InvalidDataException("Unterminated case");

internal sealed class Subscription<T>(IAsyncEnumerable<T> stream) : IAsyncDisposable
{
    readonly CancellationTokenSource stop = new();
    readonly Channel<T> values = Channel.CreateUnbounded<T>();
    Task? reader;

    internal Subscription<T> Start()
    {
        reader = Pump();
        return this;
    }
    async Task Pump()
    {
        try
        {
            await foreach (var value in stream.WithCancellation(stop.Token)) await values.Writer.WriteAsync(value);
            values.Writer.Complete();
        }
        catch (OperationCanceledException) when (stop.IsCancellationRequested) { values.Writer.Complete(); }
        catch (Exception error) { values.Writer.Complete(error); throw; }
    }
    internal Task<T> Next() => values.Reader.ReadAsync().AsTask().WaitAsync(TimeSpan.FromSeconds(1));
    public async ValueTask DisposeAsync()
    {
        stop.Cancel();
        await reader!.WaitAsync(TimeSpan.FromSeconds(1));
        stop.Dispose();
    }
}

internal sealed class Fixture
{
    readonly Peer peer = new();
    ALLBlueChannel channel = null!;
    ALLBlueHidDevice hid = null!;
    readonly Dictionary<string, Subscription<ReadOnlyMemory<byte>>> watches = new();
    Subscription<ConnectionState>? states;
    Subscription<HidInputReport>? reports;
    Task? close;
    double elapsed;
    internal static byte[] Bytes(string value) => value == "-" ? [] : Convert.FromHexString(value);
    internal static void Equal<T>(T actual, T expected)
    {
        if (!EqualityComparer<T>.Default.Equals(actual, expected))
            throw new InvalidDataException($"Expected {expected}, got {actual}");
    }
    internal static void Compare(byte[] actual, string expected) =>
        Equal(Convert.ToHexString(actual), Convert.ToHexString(Bytes(expected)));

    static async Task Status(Func<Task> action, int expected, string? variant = null)
    {
        int status = 0;
        string? actualVariant = null;
        try { await action(); }
        catch (Exception error)
        {
            Equal(string.IsNullOrWhiteSpace(error.Message), false);
            status = error switch {
                ALLBlueOperationCanceledException e => (int)e.Code,
                ALLBlueTimeoutException => -4, ALLBlueException e => (int)e.Code,
                ALLBlueHidException e => e.Status, TimeoutException => -4, ObjectDisposedException => -5,
                _ => throw new InvalidDataException("Unexpected SDK exception", error)
            };
            actualVariant = error switch {
                ALLBlueOperationCanceledException e => e.Code.ToString(),
                ALLBlueTimeoutException => "Timeout",
                ALLBlueException e => e.Code == ErrorCode.InvalidArgument ? "InvalidArg" : e.Code.ToString(),
                _ => null
            };
        }
        Equal(status, expected);
        if (variant != null) Equal(actualVariant, variant);
    }

    internal async Task Execute(string op, string[] a)
    {
        int N(int i) => int.Parse(a[i]);
        TimeSpan Ms(int i) => TimeSpan.FromMilliseconds(N(i));
        var start = Stopwatch.GetTimestamp();
        switch (op)
        {
            case "OPEN_CHANNEL": case "OPEN_CHANNEL_WITHOUT_FF03":
                channel = peer.Channel(N(0), N(1), N(2), op.EndsWith("FF03")); break;
            case "OPEN_RADIO": break;
            case "ASSERT_WIFI_AP":
                var ap = WifiHotspot.ScanAccessPoints(TimeSpan.FromSeconds(3))[N(0)];
                Equal(ap.Ssid, "Office-" + a[0]); Equal((int)ap.Security, N(2));
                Equal(ap.Bssid, "02:00:00:00:00:0" + a[0]); Equal((int?)ap.FrequencyMhz, N(1));
                Equal((int)ap.Band, new[]{1, 2, 3, 2}[N(0)]);
                Equal((int?)ap.RssiDbm, N(0) == 3 ? (int?)-60 : null); Equal(ap.SeenTimestampMs == null, true);
                break;
            case "ASSERT_WIFI_CURRENT":
                var info = WifiHotspot.CurrentNetwork()!;
                Equal(info.Ssid, "Office-2"); Equal(info.Bssid, "02:00:00:00:00:02");
                Equal((int?)info.FrequencyMhz, 5955); Equal((int)info.Band, 3);
                Equal(info.RssiDbm == null && info.SeenTimestampMs == null, true);
                break;
            case "ASSERT_WIFI_CANCEL":
                using (var stop = new CancellationTokenSource()) {
                    var join = Task.Run(() => WifiHotspot.Connect(new("Office-0", Timeout: TimeSpan.FromSeconds(5)), stop.Token));
                    var joining = Stopwatch.StartNew();
                    while (!File.Exists(Environment.GetEnvironmentVariable("CONTRACT_WIFI_PENDING"))) {
                        if (joining.ElapsedMilliseconds > 3000) throw new TimeoutException("Wi-Fi join never started");
                        await Task.Delay(5);
                    }
                    stop.Cancel();
                    try { using var session = await join; throw new InvalidDataException("Cancelled join succeeded"); }
                    catch (OperationCanceledException ex) { Equal(ex.CancellationToken, stop.Token); }
                    catch (ALLBlueException ex) when ((int)ex.Code == N(0) || (int)ex.Code == -11) { }
                }
                break;
            case "OPEN_TCP":
                channel = AllBlue.ALLBlue.Open(new AllBlue.Endpoints.TcpEndpoint("127.0.0.1", ushort.Parse(a[0]),
                    new NetworkBinding(LocalIp: "127.0.0.1"))); break;
            case "OPEN_ACCESS_TCP":
                var accessEndpoint = new AllBlue.Endpoints.TcpEndpoint("127.0.0.1", ushort.Parse(a[0]),
                    new NetworkBinding(LocalIp: "127.0.0.1"));
                var request = AccessRequest.Open(accessEndpoint);
                using (var passive = await AllBlue.ALLBlue.AccessStatusAsync(request))
                using (var prepared = await AllBlue.ALLBlue.RequestAccessAsync(request, timeout: TimeSpan.FromSeconds(3)))
                {
                    Equal(passive, new AccessResult(AccessStatus.Ready, accessEndpoint));
                    Equal(prepared, new AccessResult(AccessStatus.Ready, accessEndpoint));
                    channel = await AllBlue.ALLBlue.OpenAsync(prepared.Endpoint!, new OpenOptions(Interactive: false));
                }
                break;
            case "ASSERT_ACCESS_UNSUPPORTED":
                using (var selected = await AllBlue.ALLBlue.RequestAccessAsync(
                    AccessRequest.Select(new AllBlue.Endpoints.TcpEndpoint("127.0.0.1", 9))))
                    Equal(selected, new AccessResult(AccessStatus.Unsupported));
                break;
            case "OPEN_UDP":
                port = ushort.Parse(a[0]);
                channel = AllBlue.ALLBlue.Open(new AllBlue.Endpoints.UdpEndpoint("127.0.0.1", port));
                packets = new Subscription<ALLBluePacket>(channel.WatchPacketsAsync()).Start();
                break;
            case "OPEN_PROBE": case "OPEN_MDNS":
                port = ushort.Parse(a[0]);
                const string host = "127.0.0.1";
                var options = new NetDiscoveryOptions { Bind = new(LocalIp: host) };
                if (op == "OPEN_PROBE")
                    options = options with { UdpProbes = new byte[]{7, 8}.Select(q => new UdpProbeSpec(port,
                        new byte[]{q}, UdpProbeTarget.Unicast, TimeSpan.FromSeconds(5), host) { LocalPort = ushort.Parse(a[1]) }).ToArray() };
                else options = options with { MdnsServiceTypes = ["_pdl-datastream._tcp"], MdnsDestination = $"{host}:{port}" };
                devices = new Subscription<ALLBlueDevice>(AllBlue.ALLBlue.DiscoverAsync(options)).Start();
                break;
            case "ASSERT_DATAGRAM":
                var packet = await packets!.Next();
                Compare(packet.Data.ToArray(), a[0]); Equal(packet.RemoteIp, "127.0.0.1"); Equal(packet.RemotePort, port);
                break;
            case "ASSERT_PROBE_RESPONSE": case "ASSERT_DNS_SD":
                var device = await devices!.Next();
                var detail = (NetDetail)device.Detail!;
                Equal(detail.Host, "127.0.0.1"); Equal(detail.Port, port);
                if (op == "ASSERT_PROBE_RESPONSE") Compare(detail.RawProbeResponse, a[0]);
                else {
                    string label = System.Text.Encoding.UTF8.GetString(Convert.FromHexString(a[0]));
                    Equal(device.Name, label); Equal(detail.ServiceInstanceName, label);
                    Equal(detail.Hostname, a[1]); Equal(detail.ServiceType, a[2]);
                    var txt = detail.TxtRecords.ToDictionary(t => t.Key, t => System.Text.Encoding.UTF8.GetString(t.Value));
                    Equal(txt["id"], "176"); Equal(txt["mode"], "raw");
                }
                break;
            case "DELAY_READ": await Task.Delay(N(0)); break;
            case "OPEN_HID": hid = peer.Hid(N(0)); break;
            case "WATCH_OPEN": watches.Add(a[0], new Subscription<ReadOnlyMemory<byte>>(channel.WatchAsync()).Start()); break;
            case "WATCH_CLOSE": await watches[a[0]].DisposeAsync(); watches.Remove(a[0]); break;
            case "WATCH_STATE_OPEN": states = new Subscription<ConnectionState>(channel.WatchStateAsync()).Start(); break;
            case "ASSERT_DISCONNECTED_EVENT":
                while (await states!.Next() != ConnectionState.Disconnected) { }
                break;
            case "ASSERT_WATCH_NEXT": Compare((await watches[a[0]].Next()).ToArray(), a[1]); break;
            case "CLEAR_READ_BUFFER": channel.ClearReadBuffer(); break;
            case "SET_CUSTOM_FLOW":
                channel.SetCustomFlow(new((uint)N(0), (uint)N(1), p =>
                    new(p.Length > 0 ? p[0] : 0, p.Length >= 3 ? p[1] | p[2] << 8 : 0)));
                break;
            case "UNSET_CUSTOM_FLOW": channel.SetCustomFlow(null); break;
            case "SCHEDULE_CLOSE": close = CloseAfter(Ms(0)); break;
            case "ASSERT_CLOSE": await channel.DisposeAsync(); break;
            case "ASSERT_TRY_READ": Compare(channel.TryRead(N(0)), a[1]); break;
            case "ASSERT_READ": Compare(await channel.ReadAsync(N(0), Ms(1)), a[2]); break;
            case "ASSERT_READ_EXACT": Compare(await channel.ReadExactAsync(N(0), Ms(1)), a[2]); break;
            case "ASSERT_READ_STATUS": await Status(() => channel.ReadAsync(N(0), Ms(1)).AsTask(), N(2)); break;
            case "ASSERT_EXACT_STATUS": await Status(() => channel.ReadExactAsync(N(0), Ms(1)).AsTask(), N(2)); break;
            case "ASSERT_CANCEL_PENDING":
                using (var stop = new CancellationTokenSource())
                {
                    var read = channel.ReadExactAsync(1, TimeSpan.FromSeconds(2), stop.Token).AsTask();
                    await Task.Delay(Ms(0));
                    Equal(read.IsCompleted, false);
                    stop.Cancel();
                    try { await read.WaitAsync(TimeSpan.FromMilliseconds(250)); throw new InvalidDataException("Read succeeded"); }
                    catch (OperationCanceledException e) { Equal(e.CancellationToken, stop.Token); }
                    catch (ALLBlueException e) when ((int)e.Code == -11) { }
                }
                break;
            case "ASSERT_NET_TRANSPORT":
                if ((int)Transport.Net != N(0)) throw new InvalidDataException("Net transport code");
                break;
            case "ASSERT_ELAPSED":
                if (elapsed < N(0) || elapsed >= N(1)) throw new InvalidDataException($"Elapsed {elapsed}ms");
                break;
            case "ASSERT_WRITE": case "ASSERT_WRITE_ERROR":
                await Status(() => channel.WriteAsync(Bytes(a[0])).AsTask(), int.Parse(a[^1]),
                    op == "ASSERT_WRITE_ERROR" ? a[1] : null); break;
            case "ASSERT_PACKET": case "ASSERT_TX_EMPTY": case "ASSERT_OUTPUT": peer.Packet(op, a); break;
            case "HID_WATCH": reports = new Subscription<HidInputReport>(hid.WatchInputReportsAsync()).Start(); break;
            case "HID_OUTPUT": await hid.WriteOutputReportAsync(byte.Parse(a[0]), Bytes(a[1])); break;
            case "HID_SEND_FEATURE": await hid.SendFeatureReportAsync(byte.Parse(a[0]), Bytes(a[1])); break;
            case "ASSERT_FEATURE": Compare(await hid.GetFeatureReportAsync(byte.Parse(a[0]), 4096), a[1]); break;
            case "ASSERT_FEATURE_STATUS": await Status(() => hid.GetFeatureReportAsync(byte.Parse(a[0]), 4096).AsTask(), N(1)); break;
            case "ASSERT_INPUT": case "ASSERT_HID_WATCH":
                var report = op == "ASSERT_INPUT" ? await hid.ReadInputReportAsync(N(0), TimeSpan.FromSeconds(1)) : await reports!.Next();
                Equal(report.ReportId, byte.Parse(a[^2])); Compare(report.Data, a[^1]); break;
            case "ASSERT_INPUT_STATUS": await Status(() => hid.ReadInputReportAsync(N(0), Ms(1)).AsTask(), N(2)); break;
            case "HID_CLEAR": hid.ClearReadBuffer(); break;
            case "HID_CLOSE": await hid.DisposeAsync(); break;
            default: peer.Control(op, a); break;
        }
        elapsed = Stopwatch.GetElapsedTime(start).TotalMilliseconds;
    }

    async Task CloseAfter(TimeSpan delay) { await Task.Delay(delay); await channel.DisposeAsync(); }

    ushort port;
    Subscription<ALLBlueDevice>? devices;
    Subscription<ALLBluePacket>? packets;

    internal async Task Finish()
    {
        if (close != null) await close;
        peer.Join();
        foreach (var subscription in watches.Values) await subscription.DisposeAsync();
        if (devices != null) await devices.DisposeAsync();
        if (packets != null) await packets.DisposeAsync();
        if (states != null) await states.DisposeAsync();
        if (reports != null) await reports.DisposeAsync();
        if (channel != null) await channel.DisposeAsync();
        if (hid != null) await hid.DisposeAsync();
        peer.Free();
    }
}
