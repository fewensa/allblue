using AllBlue;
using AllBlue.Exceptions;
using Blue = AllBlue.ALLBlue;

var rows = await Blue.DevicesAsync(Transport.Usb);
foreach (var tag in new[]{'A', 'B'}) {
    var ep = rows.Single(d => d.Id.Contains("&" + new string(tag, 3) + "&")).ToEndpoint();
    await using (var ch = await Blue.OpenAsync(ep)) {
        await ch.WriteAsync(new byte[]{0x53});
        if ((await ch.ReadExactAsync(1, TimeSpan.FromSeconds(2)))[0] != tag)
            throw new InvalidDataException("Wrong USB receipt");
    }
    if (tag == 'A') {
        try {
            await using var stale = await Blue.OpenAsync(ep);
            throw new InvalidDataException("Stale selector opened");
        } catch (ALLBlueException e) when (e.Code == ErrorCode.NotFound) {}
    }
}
