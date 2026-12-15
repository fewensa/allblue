# Apple platform requirements

Configure the **host application** before signing it. A usage description belongs in the
application’s Info.plist. A capability must also appear in its signed entitlements and,
where required, its provisioning profile. A framework’s plist cannot grant the host access.

| Operation | iOS host | macOS host |
| --- | --- | --- |
| BLE central discovery, GATT, shared CoreBluetooth manager | Set `NSBluetoothAlwaysUsageDescription`. Include `NSBluetoothPeripheralUsageDescription` for deployments before iOS 13. Background central activity needs the `bluetooth-central` value in `UIBackgroundModes`. | Set `NSBluetoothAlwaysUsageDescription`. Sandboxed apps need `com.apple.security.device.bluetooth`. |
| Bluetooth Classic accessory protocol session | MFi hardware must advertise the exact protocol string. Declare it in the `UISupportedExternalAccessoryProtocols` array. Background accessory communication needs `external-accessory` in `UIBackgroundModes`. | For ExternalAccessory sessions, declare the MFi protocol strings. Native RFCOMM uses IOBluetooth and needs Bluetooth access. |
| TCP, UDP, broadcast and local discovery | Set `NSLocalNetworkUsageDescription` for LAN peers. List the actual DNS-SD types in `NSBonjourServices` when browsing or advertising Bonjour. Multicast or broadcast operations that require the restricted multicast entitlement need `com.apple.developer.networking.multicast`. | Set `NSLocalNetworkUsageDescription` on systems with Local Network privacy. Declare Bonjour service types when using DNS-SD. Sandboxed clients need `com.apple.security.network.client`. Listening for incoming traffic needs `com.apple.security.network.server`. |
| Join Wi-Fi | Enable Hotspot Configuration (`com.apple.developer.networking.HotspotConfiguration`). The system may prompt for user consent. Call the blocking join API off the main thread. | CoreWLAN performs scans and associations. Grant location access where the OS restricts SSID or BSSID visibility. Supply `NSLocationUsageDescription` when requesting it. |
| Read current SSID and BSSID | Enable Access WiFi Information (`com.apple.developer.networking.wifi-info`). Meet Apple’s eligibility requirements, such as joining that network via Hotspot Configuration or authorized precise location. Supply `NSLocationWhenInUseUsageDescription` if requesting location. Call off the main thread. | CoreWLAN may redact identifiers until location access is granted. |
| Nearby Wi-Fi scan | The public API returns `Unsupported`. | CoreWLAN reports visible SSIDs and identifies unsupported security modes. |
| USB and HID | Public desktop USB/HID APIs are unavailable to ordinary iOS apps. Use a supported accessory transport. | Sandboxed USB access requires `com.apple.security.device.usb`. Device class and system privacy controls may impose additional restrictions. |

Denied or restricted Bluetooth access and explicit network permission denials surface as
`Permission`. A missing declaration for a requested MFi protocol also returns `Permission`.
An empty requested protocol returns `InvalidArg`. A declared protocol absent from the
accessory returns `NotFound`. Both streams belong to the session’s run loop and are closed
and unscheduled there when opening fails or the session ends.

An empty current-network result can mean there is no association or the system withheld
identity. A timeout alone cannot establish that the user denied Local Network access.
A hotspot approval prompt declined by the user returns `Permission`. Cancelling a pending
join with its cancellation handle returns `Cancelled`.

## Bonjour and Local Network access

Use the [ALLBlue Local Network Access API](LOCAL_NETWORK_ACCESS.md) for an optional foreground onboarding action on supported Apple app hosts.

On iOS, pass the declared service types (for example `_pdl-datastream._tcp`) in
the Net discovery options. ALLBlue uses
`DNSServiceBrowse` and `DNSServiceResolve` through the system responder. Each
result carries the SRV host and port, service instance, binary TXT values, and
the interface index supplied by Bonjour. Open the selected device’s endpoint
to retain that binding. Cancel the discovery subscription when leaving Scan.
The system selects the DNS destination. A custom raw mDNS destination returns
`Unsupported` on iOS.

| SDK | Request interactive discovery explicitly (optional) |
| --- | --- |
| Rust | Call `ALLBlue::discover_with_options(config, filter, true)` with the network configuration. |
| C / C++ | Call `allblue_discover_net_with_access` with `interactive = 1`, or set `NetDiscoveryConfig.interactive`. |
| Dart | Pass `interactive: true` to `ALLBlue.discover` with the net options. |
| Go | Call `net.DiscoverWithOptions` with `allblue.DiscoverOptions{Interactive: true}`. |
| Python | Pass `interactive=True` to `discover` or `discover_async` with the net options. |
| TypeScript Node | Set `interactive: true` alongside `transport: "net"` and the net options. |
| Java / Kotlin | Pass `true` for the `interactive` argument when giving the configured options to `ALLBlue.discover`. |
| Zig | Set `NetDiscoveryOptions.interactive` to `true`. |
| .NET | Set `NetDiscoveryOptions.Interactive` to `true`. |
| Swift | Call `ALLBlue.discover(options, interactive: true)`. |

Browsing a declared Bonjour service type on iOS requires the two plist entries
above. Apple requires the multicast entitlement for operations such as raw
multicast or broadcast. Joining a hotspot leaves Local Network authorization
to the subsequent LAN operation. An observed DNS-SD policy denial surfaces as
`Permission`. A silent network or an expired service resolve provides no
evidence of the user's authorization state. After changing access in Settings,
start a fresh discovery.

With `NSLocalNetworkUsageDescription` present, explicit Net discovery and LAN
TCP or UDP opens can start with the default `interactive = false`. iOS evaluates
Local Network consent during the browse or socket operation and may show its
alert on first use. A missing usage description returns a permission error
with the message “Missing application configuration.” Wildcard discovery skips
Net. Opening a socket that needs to join a Wi-Fi hotspot requires
`interactive = true`. An existing matching association can be reused.

A silent LAN access query still returns `RequiresOperation` on a configured
iOS host, including after the user grants access. MiniApp DNS-SD uses the
host's own discovery API and support rules.

macOS 15 and later apply Local Network privacy to LAN operations. The macOS
backend continues to perform DNS-SD using sockets. It propagates an observed
socket permission error, and an unanswered packet leaves permission unknown.
[Apple TN3179, Understanding local network privacy](https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy)
