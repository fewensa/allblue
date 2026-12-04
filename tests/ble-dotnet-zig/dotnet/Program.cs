using AllBlue;
using AllBlue.Endpoints;
using AllBlue.Exceptions;

static void Check(bool value) { if (!value) throw new Exception("BLE fixture assertion failed"); }
static async Task Expect(ErrorCode code, Func<Task> run)
{
    try { await run(); }
    catch (ALLBlueException e) when (e.Code == code) { return; }
    throw new Exception($"Expected {code}");
}
using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(15));
var ct = deadline.Token;
Check(await ALLBlueBle.AdapterStateAsync(ct) == BleAdapterState.On);
await using var states = ALLBlueBle.WatchAdapterStateAsync(ct).GetAsyncEnumerator();
Check(await states.MoveNextAsync() && states.Current == BleAdapterState.On);
var devices = await AllBlue.ALLBlue.DevicesAsync(Transport.Ble, ct: ct);
var device = devices.Single(d => d.Id.EndsWith("FF"));
var ad = (DeviceDetail.BleDetail)device.Detail;
Check(ad.LocalName == "Tag 17" && ad.TxPowerDbm == -9 && ad.Address == device.Id &&
    ad.ManufacturerData.Count == 2 && ad.ServiceData["180f"].Span.SequenceEqual(new byte[] { 0, 100 }));

BleProfileCandidate[] profiles = [
    new(BleUuidMatch.Exact("ff00"), BleUuidMatch.Exact("ff02"), BleUuidMatch.Exact("ff01"), BleUuidMatch.Exact("ff03")),
    new(BleUuidMatch.Prefix("0000fff0-"), BleUuidMatch.Pattern("0000fff1-*"), BleUuidMatch.Exact("fff2"))];
var ep = (BleEndpoint)device.ToEndpoint() with { ProfileCandidates = profiles, InterChunkDelay = TimeSpan.FromMilliseconds(8),
    PreferredMtu = 247 };
await using var channel = await AllBlue.ALLBlue.OpenAsync(ep, ct);
var ble = channel.Ble ?? throw new Exception("Missing BLE capability");
var profile = await ble.GetProfileInfoAsync(ct);
Check(profile.ServiceUuid.StartsWith("0000fff0-") && profile.WriteUuid.StartsWith("0000fff1-") &&
    profile.NotifyUuid!.StartsWith("0000fff2-") && profile.FlowUuid == null && profile.WriteWithResponse);
var value = await ble.ReadCharacteristicAsync("fff3", "fff0", ct: ct);
Check(value.Length == 512 && value[511] == 255);
await Expect(ErrorCode.InvalidArgument, () => ble.ReadCharacteristicAsync("fff3", ct: ct).AsTask());
await Expect(ErrorCode.NotFound, () => ble.ReadCharacteristicAsync("fff3", "ffff", ct: ct).AsTask());
await Expect(ErrorCode.Unsupported, () => ble.ReadCharacteristicAsync("fff2", ct: ct).AsTask());
try { await ble.ReadCharacteristicAsync("fff4", timeout: TimeSpan.Zero, ct: ct); throw new Exception("Expected timeout"); }
catch (ALLBlueTimeoutException) { }
await ble.ReadCharacteristicAsync("fff4", ct: ct);
Check(await states.MoveNextAsync() && states.Current == BleAdapterState.Off);
await ble.ReadCharacteristicAsync("fff5", ct: ct);
Check(await states.MoveNextAsync() && states.Current == BleAdapterState.On);
var pending = states.MoveNextAsync().AsTask();
await states.DisposeAsync();
try { await pending; throw new Exception("Expected cancellation"); } catch (OperationCanceledException) { }

var mtu = await ble.GetMtuAsync(ct);
await using var changes = ble.WatchMtuAsync(ct).GetAsyncEnumerator();
Check(await changes.MoveNextAsync() && changes.Current == mtu);
await channel.WriteAsync(Enumerable.Range(0, 42).Select(x => (byte)x).ToArray(), ct: ct);

await Targeted.Verify(channel, ct);

await using var printer = await AllBlue.ALLBlue.OpenAsync(new BleEndpoint(devices.Single(d => d.Id.EndsWith("01")).Id,
    BleProfile.IvtFf00, WriteMode: WriteMode.IvtFf03) { WriteStallTimeout = TimeSpan.FromMilliseconds(100) }, ct);
byte[] job = Enumerable.Range(0, 25).Select(x => (byte)x).ToArray();
try { await printer.WriteAsync(job, ct: ct); throw new Exception("Missing credits should time out"); }
catch (ALLBlueTimeoutException) { }
await printer.Ble!.ReadCharacteristicAsync("ff05", ct: ct);
var partial = printer.WriteReport(job);
Check(partial.Outcome == WriteOutcome.Failure && partial.Error == ErrorCode.Timeout && partial.ConfirmedBytes == 11);
await printer.Ble.ReadCharacteristicAsync("ff04", ct: ct);
await printer.WriteAsync(job.AsMemory((int)partial.ConfirmedBytes), ct: ct);
Check((await printer.Ble.GetMtuAsync(ct)).PeerLimit == 11);

await printer.DisposeAsync();
await using var fallback = await AllBlue.ALLBlue.OpenAsync(new BleEndpoint(devices.Single(d => d.Id.EndsWith("01")).Id,
    BleProfile.IvtFf00, WriteMode: WriteMode.IvtFf03)
    { WriteStallTimeout = TimeSpan.FromMilliseconds(100), IvtFallbackOnCreditTimeout = true }, ct);
await fallback.Ble!.ReadCharacteristicAsync("ff05", ct: ct);
await fallback.WriteAsync(Enumerable.Range(128, 25).Select(n => (byte)n).ToArray(), ct: ct);
