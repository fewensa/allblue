using AllBlue.Endpoints;

var port = ushort.Parse(Environment.GetEnvironmentVariable("TCP_PORT")!);
await using var channel = await AllBlue.ALLBlue.OpenAsync(new TcpEndpoint("127.0.0.1", port));
await channel.WriteAsync(new byte[] { 0x41 });
var reply = await channel.ReadExactAsync(1, TimeSpan.FromSeconds(5));
if (reply[0] != 0x42) throw new InvalidDataException("Incorrect TCP reply");
