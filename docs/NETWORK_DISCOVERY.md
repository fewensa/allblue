# Interface-bound UDP discovery

Select an observed IPv4 address on the device network. Use that interface
binding with an explicit CIDR for directed broadcast or a bounded host sweep.
The first UDP response accepted by the caller filter stops pending UDP probes.
TCP and DNS-SD can continue while the subscription stays open. Cancel when the
caller no longer needs results.

## Java and Kotlin

```java
NetworkBinding binding = ALLBlueNet.interfaces().stream()
    .filter(row -> selectedAddress.equals(row.binding().localIp()))
    .findFirst().orElseThrow(() -> new IllegalStateException("Interface unavailable"))
    .binding();
NetDiscoveryOptions scan = new NetDiscoveryOptions(binding, Arrays.asList(
    new UdpProbeSpec(port, query, UdpProbeTarget.DIRECTED_BROADCAST, "192.168.4.0/24",
        Duration.ofSeconds(1), 0),
    new UdpProbeSpec(port, query, UdpProbeTarget.HOST_SWEEP, "192.168.5.0/28",
        Duration.ofMillis(100), 0, Duration.ofMillis(700), 14)),
    Collections.emptyList(), Collections.emptyList(), null, true, true);
try (WatchSubscription subscription = ALLBlue.discover(scan,
        device -> device.detail() instanceof NetDetail
            && isPrinterReply(((NetDetail) device.detail()).rawProbeResponse()),
        this::showDevice, this::discoveryFinished, this::showDiscoveryError)) {
    waitUntilScreenCloses();
}
```

In Kotlin, call `ALLBlueNet.interfaces()` and collect
`ALLBlue.discover(scan) { device -> isPrinterReply((device.detail() as NetDetail).rawProbeResponse()) }`.
Cancel the collecting coroutine when observation ends. An Android application
can use the same options through the initialized `ALLBlueAndroid.discover` entry.

## Swift

```swift
guard let link = try await ALLBlueNet.interfaces().first(where: {
    $0.binding.localIp == selectedAddress
}) else { return }
var scan = NetDiscoveryOptions()
scan.bind = link.binding
scan.stopUdpOnFirstMatch = true
scan.udpProbes = [
    .init(port: port, payload: query, target: .directedBroadcast("192.168.4.0/24"), interval: 1),
    .init(port: port, payload: query, target: .hostSweep("192.168.5.0/28", maxHosts: 14),
          interval: 0.1, startAfter: 0.7),
]
for try await device in ALLBlue.discover(scan, filter: { device in
    guard case .net(let detail) = device.detail else { return false }
    return isPrinterReply(detail.rawProbeResponse)
}) {
    showDevice(device)
}
```

## .NET

```csharp
var link = (await ALLBlueNet.InterfacesAsync(ct)).Single(row => row.Binding.LocalIp == selectedAddress);
var scan = new NetDiscoveryOptions {
    Bind = link.Binding,
    StopUdpOnFirstMatch = true,
    Filter = device => device.Detail is NetDetail detail && IsPrinterReply(detail.RawProbeResponse),
    UdpProbes = [
        new(port, query, UdpProbeTarget.DirectedBroadcast, TimeSpan.FromSeconds(1), "192.168.4.0/24"),
        new(port, query, UdpProbeTarget.HostSweep, TimeSpan.FromMilliseconds(100), "192.168.5.0/28") {
            MaxHosts = 14, StartAfter = TimeSpan.FromMilliseconds(700)
        }
    ],
};
await foreach (var device in ALLBlue.DiscoverAsync(scan, ct))
    ShowDevice(device);
```

## Zig

```zig
const rows = try allblue.interfaces(allocator);
defer allblue.freeInterfaces(allocator, rows);
const selected = chooseInterface(rows);
var scan = try allblue.discoverNetWithObserver(allocator, .{
    .bind = selected.bind,
    .stop_udp_on_first_match = true,
    .udp_probes = &.{
        .{ .target = .{ .directed_broadcast = "192.168.4.0/24" }, .port = port, .payload = query },
        .{ .target = .{ .host_sweep = .{ .cidr = "192.168.5.0/28", .max_hosts = 14 } },
            .port = port, .payload = query, .interval_ms = 100, .start_after_ms = 700 },
    },
}, &context, .{ .on_device = showDevice, .filter = isPrinterReply, .on_finished = finishDiscovery });
defer scan.cancel();
waitUntilScreenCloses();
```

The Zig callbacks receive borrowed device data and terminal messages. Keep the
context alive through cancellation and clone data that must outlive a callback.
