# ALLBlue for .NET 8

Use the `ALLBlue` package for a byte stream over BLE, Classic, USB or serial. Use
`ALLBlue.Hid` independently for discrete input, output and feature reports.
Report IDs are separate from the payload, including ID zero.

```csharp
using Blue = AllBlue.ALLBlue;
using AllBlue.Endpoints;

await using var channel = await Blue.OpenAsync(new SerialEndpoint("/dev/ttyUSB0"));
await channel.WriteAsync(new byte[] { 0x41, 0x54, 0x0d });
var reply = await channel.ReadAsync(256, TimeSpan.FromSeconds(2));
```

`WatchAsync` and `WatchInputReportsAsync` each subscribe independently to incoming data.
Clearing or reading the channel's read buffer does not consume subscriptions. Stream and discovery subscriptions
buffer up to 256 events in one MiB, evicting older entries as needed. A single event
larger than the arena raises `InvalidDataException`. HID input watchers use the native
256-report queue and retain oversized reports until the reader grows its buffer. Breaking from
`await foreach` drains the subscription. Flow parsers run on native threads. Keep them
short and avoid I/O or changing the channel lifetime inside a parser.

`ALLBLUE_LIB_DIR` can point at a release directory or Cargo's `release-ffi` output.
Set `ALLBLUE_BUILD_FROM_SOURCE=1` to build offline from a checkout (optionally set
`ALLBLUE_SOURCE_DIR`). Otherwise the resolver uses staged RID assets, the verified
`ALLBLUE_CACHE_DIR` cache, or a release archive with a pinned SHA-256 digest.
`ALLBLUE_OFFLINE=1` requires a warm cache or a local library. `ALLBLUE_MIRROR_URL`
overrides the release download base. Before the first pinned release, use a local
library or source build. To bundle native libraries when packing, stage them in
`src/<package>/runtimes/<rid>/native/`.

Run `dotnet test dotnet/ALLBlue.sln -c Release` with `ALLBLUE_LIB_DIR` set.
Run `dotnet pack dotnet/ALLBlue.sln -c Release` to create both NuGet packages.
