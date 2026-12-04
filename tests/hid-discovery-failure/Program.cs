using AllBlue.Hid;

using var stop = new CancellationTokenSource(TimeSpan.FromSeconds(3));
await using var devices = ALLBlueHidDevice.DiscoverAsync(ct: stop.Token).GetAsyncEnumerator();
try
{
    await devices.MoveNextAsync();
    throw new Exception("Expected terminal HID error");
}
catch (ALLBlueHidException error) when (error.Status == -9 && error.Message == "HID arrival monitor failed") { }
