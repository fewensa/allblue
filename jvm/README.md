![All Seas of Hardware I/O — Flying Fish, Sharktooth, Remora, Electric Eel and Dolphin](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# ALLBlue JVM & Android SDK

**All Seas of Hardware I/O** · BLE, Bluetooth Classic, USB, Serial, and Net, with standalone HID.

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![Java 8+](https://img.shields.io/badge/JVM-Java%208%2B%20%7C%20Kotlin%202.0-ed8b00.svg)](https://github.com/fewensa/allblue/tree/main/jvm)
[![Android API 21+](https://img.shields.io/badge/Android-minSdk%2021%20%7C%204--ABI%20AAR-3ddc84.svg)](https://github.com/fewensa/allblue/releases)

> **ALLBlue Marine Codename — The Legendary Sea (Java 8, Kotlin Coroutines/Flow & Android AAR)**: Zero-dependency Java 8 `AutoCloseable` + `CompletableFuture`, Kotlin `Flow` DSLs, and 4-ABI Android `.aar` bundles.

The `jvm/` and `platforms/android/` modules deliver **ALLBlue**'s compact zero-Tokio native engine across Desktop JVM (`linux`, `macos`, `windows`) and Android (`arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86`, NDK r27 `0x4000` page-aligned for Android 15+). Every read and write operation provides 100% symmetric `byte[]`, `(byte[], int offset, int length)`, and `ByteBuffer` overloads (taking a zero-copy JNI fast path automatically when `buffer.isDirect()` is `true`).

---

## Platform & Capability Support

| Capability | Android | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: | :---: |
| **BLE** *(GATT Central)* | ✅ | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(RFCOMM SPP)* | ✅ | ✅ | ✅ | ✅ |
| **Bluetooth Classic** *(Apple MFi `ExternalAccessory`)* | — | ✅ | — | — |
| **USB** *(Bulk / Vendor / Printer)* | ✅ | ✅ | ✅ | ✅ |
| **Serial** *(UART / USB-Serial)* | ✅ | ✅ | ✅ | ✅ |
| **Net** *(Raw TCP / UDP & UDP / mDNS Discovery)* | ✅ | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Direct SoftAP Connect)* | ✅ | ✅ | ✅ | ✅ |
| **Wi-Fi Hotspot** *(Nearby SSID Scan)* | ✅ | ✅ | ✅ | ✅ |
| **HID** *(Standalone `allblue-hid`)* | ✅ | ✅ | ✅ | ✅ |

HID report I/O uses the standalone companion. Android hotspot association requires API 29 or later.

---

## Classic accessory changes on macOS

Register the observer before reading the initial `ALLBlue.devices(Transport.CLASSIC)` snapshot. Use the connection ID and one of the accessory's advertised, app-declared protocol strings when opening the channel.

```java
try (ALLBlueClassic.AccessoryWatcher changes = ALLBlueClassic.watchAccessories()) {
    ALLBlueClassic.AccessoryEvent event = changes.next(true);
    if (event != null && event.attached) {
        try (ALLBlueChannel channel = ALLBlue.open(ClassicEndpoint.builder(event.device.id())
                .mfiProtocol(declaredProtocol).build())) {
            channel.write(payload);
        }
    }
}
```

Kotlin exposes `io.allblue.kotlin.ALLBlueClassic.watchAccessories()` as a cold Flow. Cancelling collection unregisters the observer. The system Bluetooth accessory picker requires iOS and returns `Unsupported` on desktop and Android. Android and other non-Apple hosts also return `Unsupported` for ExternalAccessory observation.

## Caller-owned connections

Implement `CustomDriver` around an existing connection. In `attach`, subscribe to incoming bytes and forward each stream fragment or complete datagram to `sink.receive(packet)`. In `detach`, unsubscribe that sink and wake pending operations. Use `Framing.DATAGRAM` for UDP. In `writePacket`, return the confirmed length, poll `write.isCancelled()` during waits, and call `write.submitted()` at backend submission when the driver advertises that observation.

```java
try (ALLBlueChannel channel = ALLBlue.open(new CustomEndpoint(driver))) {
    channel.write(command);
}
```

```kotlin
ALLBlue.open(CustomEndpoint(driver)).use { channel ->
    channel.write(command)
}
```

Implement `CustomGattDriver` when the external session supplies characteristic reads, resolved profile information and MTU observations. Java can then use `channel instanceof BleChannel`, and Kotlin can use `channel is CoroutinesBleChannel`.

The default is borrowed. Pass `CustomEndpoint.Ownership.TRANSFERRED` to close the external connection on channel close. Ownership starts immediately before `attach`. A partial attach failure detaches its sink and closes a transferred driver once. Each open supplies a fresh sink. Android caller-managed connections can use the same endpoint without acquiring system transport permissions.

## Artifact Coordinates

| Artifact (`group = io.allblue`) | Runtime Scope | Transports & Capabilities |
| :--- | :--- | :--- |
| `io.allblue:allblue-java` | Desktop Java 8+ *(zero 3rd-party deps)* | `ALLBlue` (`open`, `devices`, `discover`), `ALLBlueChannel`, `CompletableFuture`, `InputStream` / `OutputStream` |
| `io.allblue:allblue-kotlin` | Desktop & Android Kotlin (`kotlinx-coroutines-core`) | `io.allblue.kotlin.ALLBlue`, `CoroutinesALLBlueChannel`, cold `Flow` streams, endpoint DSL builders, `ALLBlueHid` |
| `io.allblue:allblue-hid` | Desktop Java 8+ *(standalone Anglerfish HID)* | `ALLBlueHidDevice` (`Output`, `Input`, and `Feature` reports with explicit `byte` report IDs) |
| `io.allblue:allblue-android` | Android `minSdk 21` (`.aar`, 4 ABIs) | `ALLBlueAndroid` host init, runtime permission preflight, BLE GATT, Classic RFCOMM, USB OTG & USB-Serial |
| `io.allblue:allblue-hid-android` | Android `minSdk 21` (`.aar`, 4 ABIs) | Standalone 4-ABI Android native `liballblue_hid.so` bundle (`io.allblue.hid.android`) |

---

## Installation (Gradle / Maven)

### Public Maven repository

Starting with `0.2.1`, all seven `io.allblue` artifacts are available without credentials.
For Android HID, `io.allblue:allblue-hid-android:0.4.0` brings in the Java HID API and the native libraries.

```kotlin
// settings.gradle.kts
dependencyResolutionManagement {
    repositories {
        maven { url = uri("https://maven-central.storage-download.googleapis.com/maven2") }
        maven {
            url = uri("https://raw.githubusercontent.com/fewensa/allblue-release/main/maven")
            content { includeGroup("io.allblue") }
        }
    }
}
```

```groovy
// settings.gradle
dependencyResolutionManagement {
    repositories {
        maven { url = uri('https://maven-central.storage-download.googleapis.com/maven2') }
        maven {
            url = uri('https://raw.githubusercontent.com/fewensa/allblue-release/main/maven')
            content { includeGroup 'io.allblue' }
        }
    }
}
```

```xml
<!-- pom.xml -->
<repositories>
  <repository>
    <id>allblue</id>
    <url>https://raw.githubusercontent.com/fewensa/allblue-release/main/maven</url>
  </repository>
</repositories>
```

For Maven builds, add this mirror under the existing `<mirrors>` element in `~/.m2/settings.xml`.
It also covers Maven plugins from Central.

```xml
<mirror>
  <id>google-central-mirror</id>
  <mirrorOf>central</mirrorOf>
  <url>https://maven-central.storage-download.googleapis.com/maven2</url>
</mirror>
```

### 1. Primary Repository — GitHub Packages Maven

For GitHub Packages, use a GitHub username and a token with package read access. Configure `https://maven.pkg.github.com/fewensa/allblue` in `settings.gradle.kts` (or `pom.xml`):

```kotlin
// settings.gradle.kts
dependencyResolutionManagement {
    repositories {
        maven { url = uri("https://maven-central.storage-download.googleapis.com/maven2") }
        google()
        maven {
            url = uri("https://maven.pkg.github.com/fewensa/allblue")
            credentials {
                username = providers.gradleProperty("gpr.user").orElse(providers.environmentVariable("GITHUB_ACTOR")).orNull
                password = providers.gradleProperty("gpr.key").orElse(providers.environmentVariable("GITHUB_TOKEN")).orNull
            }
        }
    }
}
```

```kotlin
// Desktop JVM (build.gradle.kts)
dependencies {
    implementation("io.allblue:allblue-java:0.4.0")
    implementation("io.allblue:allblue-kotlin:0.4.0") // optional Kotlin Coroutines & Flow facade
    implementation("io.allblue:allblue-hid:0.4.0")    // optional standalone HID companion
}

// Android App / Library (build.gradle.kts)
dependencies {
    implementation("io.allblue:allblue-android:0.4.0")
    implementation("io.allblue:allblue-kotlin:0.4.0")      // optional Kotlin Coroutines & Flow
    implementation("io.allblue:allblue-hid-android:0.4.0") // optional standalone HID AAR
}
```

### 2. Secondary Fallback — JitPack (Tokenless Public Resolver)

When consuming without GitHub Packages credentials, resolve tagged releases (`v0.4.0`) from JitPack:

```kotlin
// settings.gradle.kts
repositories {
    maven { url = uri("https://maven-central.storage-download.googleapis.com/maven2") }
    google()
    maven { url = uri("https://jitpack.io") }
}

// build.gradle.kts — com.github.fewensa.allblue:<artifact>:v0.4.0
dependencies {
    implementation("com.github.fewensa.allblue:allblue-java:v0.4.0")
    implementation("com.github.fewensa.allblue:allblue-kotlin:v0.4.0")
    implementation("com.github.fewensa.allblue:allblue-hid:v0.4.0")
    // Android AARs:
    // implementation("com.github.fewensa.allblue:allblue-android:v0.4.0")
    // implementation("com.github.fewensa.allblue:allblue-hid-android:v0.4.0")
}
```

### 3. Offline / Direct GitHub Release Archives

Attach `allblue-v0.4.0-android-universal.aar` or `allblue-hid-v0.4.0-android-universal.aar` from [GitHub Releases](https://github.com/fewensa/allblue/releases) directly (`implementation(files("libs/allblue-v0.4.0-android-universal.aar"))`), or build desktop JARs from source via `./gradlew assemble`.

---

## Architecture & Broadcast-Tee Channel Flow

```mermaid
flowchart LR
    HW["Endpoint<br/>BleEndpoint · ClassicEndpoint<br/>UsbEndpoint · SerialEndpoint · TcpEndpoint · UdpEndpoint"]
    TEE(("Native<br/>Broadcast-Tee"))
    TA["Track A · Push Subscriptions & Flows<br/>Java: ch.watch(Consumer&lt;byte[]&gt;) / watchState(...)<br/>Kotlin: ch.watch(): Flow&lt;ByteArray&gt;"]
    TB["Track B · Symmetric Pull Reads<br/>byte[] · slice (byte[], off, len) · Direct ByteBuffer<br/>clearReadBuffer() leaves Track A intact"]
    TX["Outbound WriteMode<br/>DEFAULT (0) · SINGLE_PACKET (1) · CHUNKED (2)<br/>IVT_FF03 (3) · CUSTOM_FLOW (1000)"]

    HW -- "Inbound RX" --> TEE
    TEE --> PACKETS["Packet boundaries · watchPackets"]
    TEE --> TA
    TEE --> TB
    TX -- "write / writeAsync" --> HW
```

---

## Transport Capabilities

The query is synchronous and does not prompt for permissions. If an older native library lacks the query, the SDK returns an empty set. Kotlin exposes the same methods on `io.allblue.kotlin.ALLBlue`. The Android facade delegates to the same native query.

```java
Set<Transport> available = ALLBlue.supportedTransports();
boolean showUsb = ALLBlue.supportsTransport(Transport.USB);
AccessResult access = ALLBlue.accessStatus(AccessRequest.discover(Transport.USB));
if (access.status() == AccessStatus.UNSUPPORTED) System.out.println(access.message());
```

## Quick Start

### Java 8 (`io.allblue.java.ALLBlue` & Zero-Copy Direct `ByteBuffer`)

```java
import io.allblue.core.*;
import io.allblue.core.endpoint.*;
import io.allblue.hid.*;
import io.allblue.java.ALLBlue;
import java.nio.ByteBuffer;
import java.time.Duration;
import java.util.List;

public final class PrinterDemo {
    public static void printAndReadAck(byte[] payload) {
        // 1. Snapshot attached USB devices matching Vendor ID 0x0FE6
        List<ALLBlueDevice> devices = ALLBlue.devices(
            Transport.USB,
            d -> d.detail() instanceof UsbDetail u && u.vid() == 0x0FE6
        );

        // 2. Direct ByteBuffer automatically takes the zero-copy JNI fast path
        ByteBuffer direct = ByteBuffer.allocateDirect(payload.length);
        direct.put(payload).flip();

        Endpoint ep = devices.isEmpty()
            ? UsbEndpoint.builder(0x0FE6, 0x811E).backend(UsbEndpoint.Backend.AUTO).build()
            : devices.get(0).toEndpoint();

        try (ALLBlueChannel ch = ALLBlue.open(ep);
             WatchSubscription tap = ch.watch(pkt -> System.out.println("RX " + pkt.length + " B"))) {
            ch.clearReadBuffer();
            ch.write(direct, WriteMode.DEFAULT);
            byte[] ack = ch.readExact(4, Duration.ofSeconds(2));
        }

        // 3. Standalone HID reports (io.allblue.hid.ALLBlueHidDevice)
        List<ALLBlueHidInfo> hidList = ALLBlueHidDevice.devices(i -> i.vid() == 0x05E0);
        if (!hidList.isEmpty()) {
            try (ALLBlueHidDevice hid = ALLBlueHidDevice.open(hidList.get(0))) {
                hid.writeOutputReport((byte) 0x01, new byte[] { (byte) 0xA0, 0x01, 0x00 });
                HidInputReport rep = hid.readInputReport(64, Duration.ofSeconds(2));
            }
        }
    }
}
```

### Kotlin Coroutines, Cold `Flow`, and Endpoint DSLs (`io.allblue.kotlin`)

```kotlin
import io.allblue.core.BleProfile
import io.allblue.core.FlowDecision
import io.allblue.core.Transport
import io.allblue.core.WriteMode
import io.allblue.kotlin.ALLBlue
import io.allblue.kotlin.bleEndpoint
import io.allblue.kotlin.use
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.flow.first

suspend fun printOverBleKotlin(payload: ByteArray): ByteArray {
    // Cancelling or taking `.first()` automatically closes the native OS scan via `awaitClose`
    val found = ALLBlue.discover(Transport.BLE) { d ->
        d.name()?.startsWith("PRT-") == true
    }.first()

    val endpoint = bleEndpoint(found.id()) {
        profile = BleProfile.CUSTOM
        serviceUuid = "6e400001-b5a3-f393-e0a9-e50e24dcca9e"
        writeUuid   = "6e400002-b5a3-f393-e0a9-e50e24dcca9e"
        notifyUuid  = "6e400003-b5a3-f393-e0a9-e50e24dcca9e"
        flowUuid    = "6e400004-b5a3-f393-e0a9-e50e24dcca9e"
        writeMode   = WriteMode.CUSTOM_FLOW
        customFlow(initialCredits = 8, initialMtu = 200) { pkt ->
            if (pkt.size >= 4 && (pkt[0].toInt() and 0xFF) == 0xA5) {
                FlowDecision(pkt[1].toInt() and 0xFF, (pkt[2].toInt() and 0xFF) or ((pkt[3].toInt() and 0xFF) shl 8))
            } else {
                FlowDecision.NO_CHANGE
            }
        }
    }

    return ALLBlue.open(endpoint).use { ch ->
        ch.clearReadBuffer()
        ch.write(payload, WriteMode.CUSTOM_FLOW)
        ch.readExact(4, timeout = 3.seconds)
    }
}
```

### Android Initialization & Permission Preflight (`io.allblue.android.ALLBlueAndroid`)

Call `ALLBlueAndroid.init(context)` once (e.g., in `Application.onCreate()` or `Activity.onCreate()`). It extracts and retains only `context.getApplicationContext()`, preventing `Activity` memory leaks while registering the BLE GATT, Classic RFCOMM, and USB Host OTG bridges:

```java
import android.content.Context;
import io.allblue.android.ALLBlueAndroid;
import io.allblue.android.ALLBlueAndroidHost.PermissionOperation;
import io.allblue.android.ALLBlueAndroidHost.PermissionPreflightResult;
import io.allblue.core.ALLBlueChannel;
import io.allblue.core.WriteMode;
import io.allblue.core.endpoint.BleEndpoint;

public final class AndroidPrinterManager {
    public static void setupAndOpen(Context context, String macAddress, byte[] data) {
        // Safe to call multiple times; stores ApplicationContext only
        ALLBlueAndroid.init(context);

        // Structured preflight check (evaluates BLUETOOTH_SCAN / BLUETOOTH_CONNECT on API 31+
        // or BLUETOOTH / BLUETOOTH_ADMIN / ACCESS_FINE_LOCATION on API 23-30)
        PermissionPreflightResult check = ALLBlueAndroid.preflight(PermissionOperation.BLE_CONNECT);
        if (!check.isGranted()) {
            throw new IllegalStateException("Request permissions first: " + check.getMissingPermissions());
        }

        try (ALLBlueChannel ch = ALLBlueAndroid.open(
                BleEndpoint.builder(macAddress).writeMode(WriteMode.IVT_FF03).build())) {
            ch.write(data);
        }
    }
}
```

For Android USB Host OTG peripherals, `ALLBlueAndroid` also exposes `usbDevices()`, `requestUsbPermission(UsbDevice, timeoutMillis)`, `openUsbDeviceFd(UsbDevice)`, and `closeUsbConnection(fd)`.

---

### Bound an open operation

```java
OpenRetry retry = new OpenRetry(2, Duration.ofMillis(300), Duration.ofSeconds(8));
try (ALLBlueChannel channel = ALLBlue.open(endpoint, false, retry)) {
    channel.write(payload);
}
```

```kotlin
val retry = OpenRetry(2, Duration.ofMillis(300), Duration.ofSeconds(8))
ALLBlue.open(endpoint, interactive = false, retry = retry).use { it.write(payload) }
```

Use `java.time.Duration` in both examples. The native dispatcher applies a single
deadline to access, connection attempts and waits. Cancelling the Java future or
Kotlin coroutine cancels a pending open. A concrete custom driver is attached
once. If attach finishes after cancellation or timeout, its channel is closed.

### Observe discovery activity

Java and Android return an independently closeable subscription. The first
callback reports the current state. Closing the observer leaves the search running.

```java
try (WatchSubscription state = ALLBlue.watchDiscoveryState(Transport.NET, System.out::println)) {
    boolean searching = ALLBlue.isDiscovering(Transport.NET);
}
```

With Kotlin, collect `ALLBlue.watchDiscoveryState(Transport.NET)` as a
`Flow<Boolean>` or call `ALLBlue.isDiscovering(Transport.NET)` for a snapshot.

## API Reference Summary

- **Entrypoints**: `io.allblue.java.ALLBlue` (Desktop Java), `io.allblue.android.ALLBlueAndroid` (Android), and `io.allblue.kotlin.ALLBlue` (Kotlin `suspend` + `Flow`), each exposing `open`, `devices`, and `discover`.
- **`ALLBlueChannel` (`io.allblue.core`)**: `state()`, `maxPacketSize()`, symmetric `write` / `writeAsync`, `read` / `readAsync`, `readExact` / `readExactAsync`, `tryRead`, `clearReadBuffer()`, `watch(...)`, `watchState(...)`, `setCustomFlow(...)`, `close()`, plus Java stream adapters `asInputStream(Duration)` and `asOutputStream(WriteMode)`.
- **Exceptions**: Unchecked `ALLBlueException` (`code()`) with typed subclasses `InvalidArgument (-1)`, `NotFound (-2)`, `Permission (-3)`, `Timeout (-4)`, `Disconnected (-5)`, `PacketTooBig (-6)`, `Unsupported (-7)`, `Busy (-8)`, `Io (-9)`, and `Internal (-10)`; `HidException` (`code()`) for `allblue-hid`.

---

## Desktop JNI Library Resolution & Environment Overrides

On Desktop JVM (`linux-{x86_64-gnu,aarch64-gnu,armv7-gnueabihf}`, `macos-universal`, `windows-{x86_64,aarch64,i686}`), `NativeLibraryLoader` resolves `liballblue` and `liballblue_hid` automatically:

| Property / Environment Variable | Behavior |
| :--- | :--- |
| `-Dallblue.lib.dir` / `ALLBLUE_LIB_DIR` | Loads `liballblue` / `liballblue_hid` (or `*_ffi`) directly from this directory. |
| `ALLBLUE_BUILD_FROM_SOURCE=1` | Builds `allblue-ffi` / `allblue-hid-ffi` locally via Cargo (`--profile release-ffi`). |
| `ALLBLUE_CACHE_DIR` | Overrides the SHA-256 verified desktop archive cache path. |
| `ALLBLUE_MIRROR_URL` | Overrides `https://github.com/fewensa/allblue/releases/download`. |
| `ALLBLUE_OFFLINE=1` | Disables network downloads; requires `ALLBLUE_LIB_DIR`, source build, or verified cache hit. |

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).

### Disconnect reason

Java and Kotlin can inspect the first observed cause as soon as the state changes to disconnected.
The reason is absent while connected and stays available after close. A native diagnostic, when present,
contains the backend status and message.

```java
try (WatchSubscription events = channel.watchState(state -> {
    if (state == ConnectionState.DISCONNECTED) showCause(channel.disconnectReason().kind());
})) {
    // Use the connection while listening for its terminal event.
}
```

```kotlin
channel.watchState().first { it == ConnectionState.DISCONNECTED }
showCause(channel.disconnectReason!!.kind())
```

### BLE advertisements

For BLE discovery results, use `device.id()` or `device.toEndpoint()` to reopen a device.
`device.name()` is its display name. `BleDetail.localName()` is the advertised name,
and `address()` is present only when the OS reports an address.
`manufacturerRecords()` preserves every raw frame in order, including repeated company IDs.
`manufacturerData()` and `manufacturerCompanyId()` retain the legacy first-frame view.
`serviceData()` maps service UUIDs to payloads and `txPowerDbm()` returns the signed
advertised power or null. Kotlin callers can use the same detail methods on devices from the discovery flow.

### Write progress and cancellation

Java `channel.writeReport(payload, onSubmitted)` and Kotlin `channel.writeReport(payload) { ... }`
return the confirmed prefix, the count submitted with unknown delivery (nullable), and the unsent suffix.
The report carries the backend's confirmation level and any operational error.
When supported, the submission callback runs once before the report returns.
OS acceptance means the host accepted the bytes. A per-write last-packet wait
(`sendDone`) concerns this write milestone; application-level acknowledgement requires a peer response.

For a targeted BLE write, Java accepts `channel.writeReport(payload, mode, withResponse, characteristicUuid, onSubmitted)`.
Kotlin accepts `channel.writeReport(payload, withResponse = true, characteristicUuid = uuid)`.
An asynchronous targeted write reserves its cancellation ticket before executor or dispatcher scheduling.
Call `channel.cancelWrites()` from another thread or coroutine to cut off active and queued native writes.
Subsequent writes on the live channel can proceed.

Standalone HID uses `device.writeReport(reportId, payload, onSubmitted)` in Java and
`device.writeReportAsync(reportId, payload)` in Kotlin. Call `device.cancelWrites()` to cut off
queued and active output reports. Counts exclude the report ID and any OS padding.
Input and feature reports stay available. An opaque driver reports driver acceptance
and omits the submission callback when it cannot observe submission.

### BLE adapter and connected GATT capabilities

`ALLBlueBle.adapterState()` reads passive adapter readiness. Java
`watchAdapterState(listener, onError)` returns a cancellable subscription with the initial state and updates.
Kotlin's `ALLBlueBle.watchAdapterState()` exposes a cold flow.

```java
BleEndpoint endpoint = BleEndpoint.builder(device.id()).preferredMtu(247)
        .writeStallTimeout(Duration.ofSeconds(3)).ivtFallbackOnCreditTimeout(false)
        .profileCandidates(Arrays.asList(
                new BleProfileCandidate(BleUuidMatch.exact("FF00"), BleUuidMatch.exact("FF02"),
                        BleUuidMatch.exact("FF01"), BleUuidMatch.exact("FF03")),
                new BleProfileCandidate(BleUuidMatch.prefix("0000fff0-"), BleUuidMatch.exact("FFF1"),
                        BleUuidMatch.exact("FFF2"), null)))
        .interChunkDelay(Duration.ofMillis(8)).build();
try (BleChannel channel = ALLBlue.open(endpoint)) {
    BleProfileInfo selected = channel.profileInfo();
    byte[] status = channel.readCharacteristic(statusUuid, selected.serviceUuid(), Duration.ofSeconds(2));
    BleMtu limits = channel.mtu();
}
```

```kotlin
val endpoint = bleEndpoint(device.id()) { preferredMtu = 247; writeStallTimeout = 3.seconds }
ALLBlue.open(endpoint).use { channel ->
    val value = channel.readCharacteristic(statusUuid)
    val limits = channel.mtu()
}
```

A read issues one ATT request with capacity for the maximum attribute value (512 bytes).
Supply a service when the requested characteristic appears in several services.
MTU snapshots distinguish observed ATT MTU, platform payload, IVT peer limit and effective chunk size.
MTU observation is available when the backend can report changes. Explicit profile UUIDs take precedence
over ordered candidates. The native resolver checks matching properties and rejects unresolved ties.
The optional delay applies between chunks of one write. Default pacing is zero and credit fallback is opt-in.

Java and Kotlin TCP channels expose `channel.netInfo()`. It retains the
observed local and remote IP, port, and IPv6 scope after close. Missing fields,
non-TCP channels, and older libraries without the native query return null
for the respective field or snapshot.

### Standalone HID discovery state

Java observers receive the current state when they subscribe. Closing the last
discovery subscription releases the shared native monitor.

```java
try (HidSubscription state = ALLBlueHidDevice.watchDiscoveryState(System.out::println);
     HidSubscription search = ALLBlueHidDevice.discover(info -> System.out.println(info.id()))) {
    boolean searching = ALLBlueHidDevice.isDiscovering();
    search.checkStatus(); // Throws on a terminal provider error.
}
```

Kotlin collectors can use `ALLBlueHid.watchDiscoveryState()` and read a snapshot
with `ALLBlueHid.isDiscovering()`. Cancelling a collector releases its observer.


## Device access

Call `ALLBlue.accessStatus(request)` to check host prerequisites silently.
Call `ALLBlue.requestAccess(request)` from a user action for explicit consent,
device selection, or Classic pairing with the system prompt. On Java, the
async methods return cancellable futures. Kotlin exposes suspend functions
for both operations. Android apps use the same flow through `ALLBlueAndroid`
after installing the app host with `init(Context)` and supplying the
foreground activity when the platform requires one.
Java and Kotlin also accept `interactive` on transport discovery so SDK host
authorization runs during discovery startup. Closing the subscription cancels
startup and releases the scan lease.

```java
AccessRequest request = AccessRequest.open(device.toEndpoint());
AccessResult access = ALLBlue.requestAccess(request);
if (access.status() == AccessStatus.READY && access.endpoint() != null) {
    try (ALLBlueChannel channel = ALLBlue.open(access.endpoint(), false, null)) {
        // Use the authorized attachment.
    }
}
```


### Classic pairing challenges

`AccessRequest.pair(endpoint)` uses host-managed pairing. To supply an app PIN
or confirmation on Linux BlueZ, Windows WinRT, or macOS IOBluetooth, pass a
`PairingHandler` to `AccessRequest.pair`. The handler receives one prompt at a
time for the requested peer and returns a `CompletionStage<PairingReply>`.
Android uses its system bonding flow and returns `UNSUPPORTED` for app-supplied
handlers. `accessStatus` checks readiness without calling the handler.

```java
AccessRequest request = AccessRequest.pair(classicEndpoint, challenge ->
        pairingUi.ask(challenge)); // Returns CompletionStage<PairingReply>.
CompletableFuture<AccessResult> pairing = ALLBlue.requestAccessAsync(request);
```

Dispatch UI work to the app's UI thread. Cancel the future, or cancel the
calling Kotlin coroutine, to stop the pending request. A reply received after
cancellation or the request deadline is discarded.

### Standalone HID open retry

Java accepts a `HidOpenRetry` on `ALLBlueHidDevice.open(info, retry)` or
`openAsync(info, retry, executor)`. Kotlin uses `ALLBlueHid.open(info, retry)`
and propagates coroutine cancellation to native open. Android clients can pass
an already granted USB descriptor through the corresponding `openAndroidFd`
methods while retaining ownership of the original descriptor.

## Selecting an Android profile

`io.allblue:allblue-android` remains the full four-ABI AAR. Use one AAR per app.
For ARM64 devices and wireless transports only, use the matching release:

```kotlin
implementation("io.allblue:allblue-android-wireless-arm64:<version>")
```

The `-arm` suffix includes both ARM ABIs. The unsuffixed ABI variant also
supports x86 emulators. See the [native distribution guide](https://github.com/fewensa/allblue/blob/main/docs/NATIVE_DISTRIBUTIONS.md)
for the full coordinate matrix and size budgets.
