using AllBlue;
using AllBlue.Endpoints;
using AllBlue.Hid;
using Blue = AllBlue.ALLBlue;

static void Require(bool ok, string detail) {
    if (!ok) throw new InvalidDataException(detail);
}
static bool Reject(ALLBlueDevice device) {
    Require(device.ToEndpoint() is SerialEndpoint, "serial endpoint");
    return false;
}

static async Task Bus(string kind) {
    static string Env(string key) => Environment.GetEnvironmentVariable(key)!;
    static ushort Id(string key) => ushort.Parse(Env(key));
    var limit = TimeSpan.FromSeconds(5);
    if (kind == "hid") {
        var info = ALLBlueHidDevice.Devices(d => d.Vid == Id("VHIL_HID_VID") && d.Pid == Id("VHIL_HID_PID")).Single();
        await using var dev = await ALLBlueHidDevice.OpenAsync(info);
        var data = Enumerable.Repeat((byte)0x53, 64).ToArray();
        await dev.WriteOutputReportAsync(0, data);
        var report = await dev.ReadInputReportAsync(64, limit);
        Require(report.ReportId == 0 && report.Data.SequenceEqual(data), "HID echo");
        return;
    }
    Endpoint endpoint = kind switch {
        "ble" => new BleEndpoint(Env("VHIL_BLE_ADDR")),
        "spp" => new ClassicEndpoint(Env("VHIL_SPP_ADDR"), Secure: false) {
            RfcommChannel = Environment.GetEnvironmentVariable("VHIL_RFCOMM_CHANNEL") is string n ? byte.Parse(n) : null
        },
        "usb" => new UsbEndpoint(Id("VHIL_USB_VID"), Id("VHIL_USB_PID")),
        _ => throw new ArgumentException(kind)
    };
    await using var channel = await Blue.OpenAsync(endpoint);
    byte[] frame = [0, 83, 255];
    await channel.WriteAsync(frame, kind == "ble" ? WriteMode.IvtFf03 : WriteMode.Default);
    Require((await channel.ReadExactAsync(3, limit)).SequenceEqual(frame), "bus echo");
}

var kind = Environment.GetEnvironmentVariable("VHIL_CASE")!;
if (kind != "serial") { await Bus(kind); return; }
Require(Blue.Devices(Transport.Serial, Reject).Count == 0, "serial predicate");
using var stop = new CancellationTokenSource();
await using var scan = Blue.DiscoverAsync(Transport.Serial, Reject, stop.Token).GetAsyncEnumerator();
var discovery = scan.MoveNextAsync().AsTask();
stop.Cancel();
try {
    await discovery;
    throw new InvalidDataException("filtered discovery did not cancel");
} catch (OperationCanceledException) { }
Require(ALLBlueHidDevice.Devices(_ => false).Count == 0, "HID predicate");
var path = Environment.GetEnvironmentVariable("VHIL_PTY_PATH")!;
await using var ch = await Blue.OpenAsync(new SerialEndpoint(path));
Require(ch.State == ConnectionState.Connected && ch.MaxPacketSize > 0, "channel state");
var limit = TimeSpan.FromSeconds(5);
await using var watcher = ch.WatchAsync().GetAsyncEnumerator();
using var stateStop = new CancellationTokenSource();
await using var states = ch.WatchStateAsync(stateStop.Token).GetAsyncEnumerator();
var state = states.MoveNextAsync().AsTask();
var marker = watcher.MoveNextAsync().AsTask();
await ch.WriteAsync(new byte[] { 0xa5 });
Require(await marker.WaitAsync(limit) && watcher.Current.Span.SequenceEqual(new byte[] { 0xa5 }), "marker");
ch.ClearReadBuffer();
Require(ch.TryRead().Length == 0, "clear");
Require((int)WriteMode.CustomFlow == 1000, "mode");
ch.SetCustomFlow(new CustomFlowConfig(256, 64, _ => new FlowDecision()));
var payload = Enumerable.Range(0, 256).Select(i => (byte)i).ToArray();
await ch.WriteAsync(payload, WriteMode.CustomFlow);
var first = await ch.ReadAsync(1, limit);
var tail = await ch.ReadExactAsync(255, limit);
Require(first.Concat(tail).SequenceEqual(payload), "pull bytes");
var seen = new List<byte>();
while (seen.Count < payload.Length) {
    Require(await watcher.MoveNextAsync().AsTask().WaitAsync(limit), "watch ended");
    seen.AddRange(watcher.Current.ToArray());
}
Require(seen.SequenceEqual(payload), "watch bytes");
stateStop.Cancel();
try { await state; } catch (OperationCanceledException) { }
