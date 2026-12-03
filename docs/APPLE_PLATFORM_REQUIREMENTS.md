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
