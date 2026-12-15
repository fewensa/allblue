# ALLBlue Local Network access

Use the existing ALLBlue Access API to offer an optional **Enable Local Network** action before the user chooses a device. The request has no address, service type, or endpoint. The status call reads host prerequisites silently. Run the request from a foreground user action. Discovery and open are where ALLBlue learns what the selected operation can do.

## Host setup

**iOS and iPadOS.** Put a nonempty NSLocalNetworkUsageDescription in the signed host's Info.plist. Add the actual service types to NSBonjourServices for Bonjour and grant any operation-specific entitlements. A foreground request uses Apple's TN3179 technique on active, broadcast-capable interfaces with IPv6 link-local addresses. It connects and closes UDP sockets without sending a payload. The user can change Local Network access in Settings. See [Apple platform requirements](APPLE_PLATFORM_REQUIREMENTS.md) and [TN3179](https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy).

On a configured iOS host, a silent LAN status check and a successful targetless onboarding request both report `RequiresOperation`. Apps can start explicit Net discovery or open a LAN TCP or UDP endpoint with the default `interactive = false`. iOS evaluates consent on the actual operation and can prompt on first use. A missing usage description produces `MissingConfiguration` on a status check and a permission error on the operation. Wildcard discovery skips Net. Pass `interactive = true` when the endpoint needs to join a hotspot.

**macOS.** The same approach applies to app bundles on macOS 15 and later. Supply the usage description in the app bundle, and give a sandboxed client com.apple.security.network.client. An app that listens for incoming traffic can also need com.apple.security.network.server. Apple attributes the operation to responsible code. Terminal-launched tools and some system contexts receive automatic access. Standalone executables and macOS versions below 15 report Unsupported through the selector. For a signed GUI app, check System Settings → Privacy & Security → Local Network.

**Android.** For Android 17 / API 37 or later with targetSdkVersion 37 or later, declare android.permission.ACCESS_LOCAL_NETWORK in the app manifest. Keep android.permission.INTERNET for sockets. Register the application context and attach the foreground Activity using the ALLBlue Android host integration. On older devices or targets, ordinary INTERNET access returns Ready without a new prompt. Android 16's deprecated Local Network Protection opt-in uses a separate compatibility test path. Wi-Fi scan and join still use their own permissions. The Android Java or Kotlin UI should use the async request. Direct multicast/broadcast and known on-link flows check the grant without prompting. ALLBlue checks the grant before resolving a .local destination. When an endpoint selects an interface without specifying a network handle, ALLBlue uses the selected interface’s prefix. Declare the normal android.permission.ACCESS_NETWORK_STATE permission if ALLBlue should inspect the active or bound network’s routes for unicast destinations. Without route metadata, ALLBlue relies on the system socket result. Android TCP permission enforcement can surface as a timeout, so a timeout alone leaves permission unconfirmed. See [Android Local Network Protection](https://developer.android.com/privacy-and-security/local-network-permission).

| Status | Meaning for this selector |
| --- | --- |
| Ready (0) | Android has the runtime grant or legacy network access. |
| PermissionNeeded (1) | Android requires a runtime grant and the manifest declares it. |
| Denied (5) | Android reported a denied request. A later status check can observe a Settings-side change. |
| Unsupported (6) | This runtime or host has no applicable permission flow through ALLBlue. |
| RequiresOperation (7) | Apple prerequisites are present. After a request, ALLBlue attempted an operation that can trigger the alert. |
| Cancelled (9), Timeout (10) | The request was cancelled or its time budget expired. |
| MissingConfiguration (11) | Register the Android application host or supply the required manifest or Info.plist entry. |
| Unavailable (12) | No Apple socket attempt could be made, or the Android request lacked a usable foreground Activity. |

A Local Network result carries no endpoint. The C operation value is 5, and the request layout and existing status numbers stay the same. A successful Apple request cannot establish that the alert displayed or that the user granted access. An explicit OS denial on discovery or open surfaces as a permission error. A timeout or silence leaves the outcome unconfirmed.

## SDK and runtime support

| SDK | iOS and iPadOS | macOS 15+ app | Android |
| --- | --- | --- | --- |
| Rust, C, C++ | Native ALLBlue build in the app | Native ALLBlue build | Native FFI with the ALLBlue Android host bridge. Standalone Rust without the bridge returns Unsupported. |
| Swift | Apple package | Apple package | Unsupported |
| Dart and Flutter | iOS Flutter native integration | macOS native integration in the app bundle | Flutter native integration and attached Activity |
| Go, Zig | App with a compatible native build and host toolchain | Desktop native library in the app bundle | Host-provided native build and ALLBlue host bridge, when packaged by the app |
| Python | No shipped host integration | macOS native library in an app bundle | No shipped host integration |
| TypeScript Node | No shipped host integration | macOS addon and native library in an app bundle | No shipped host integration |
| TypeScript Web and MiniApp | Unsupported | Unsupported | Unsupported |
| Java and Kotlin/JVM | No shipped host integration | macOS JNI and native library in an app bundle | ALLBlue Android SDK and attached Activity |
| .NET | No shipped host integration | macOS native library in an app bundle | No shipped host integration |

Linux and Windows return Unsupported for the selector. Use normal ALLBlue discovery and open under the app's firewall and sandbox rules. Browser ALLBlue uses the discovery allowed by the selected Web device API, with browser-managed permission on those operations. MiniApp ALLBlue uses the configured host's device and socket APIs with its own sandbox and declarations. Use explicit supported socket endpoints on MiniApp where LAN discovery is unavailable.

## Scan and onboarding

A **Scan for printers** button can start Net discovery with the printer's real service types. On Android hosts that enforce the runtime grant, use the same Scan action to check or request the grant first. The optional two-button flow moves that permission step to an earlier **Enable Local Network** button. On Apple hosts, give the user time to dismiss any system prompt before starting the second action. Keep the scan subscription in the screen and cancel it on exit.

### Dart and Flutter

~~~dart
import 'dart:async';
import 'package:allblue_core/allblue_core.dart';

Future<AccessResult> enableLocalNetwork() =>
    ALLBlue.requestAccess(const AccessRequest.localNetwork());

StreamSubscription<ALLBlueDevice> scanForPrinters(
    List<String> serviceTypes, void Function(ALLBlueDevice) onPrinter,
    void Function(Object) onError) {
  return ALLBlue.discover(
    transport: Transport.net,
    net: NetDiscoveryOptions(mdnsServiceTypes: serviceTypes),
  ).listen(onPrinter, onError: onError);
}
~~~

Call scanForPrinters directly for the Apple one-button flow. For the Android one-button flow, call enableLocalNetwork from the Scan handler and continue on Ready. In the two-button flow, use enableLocalNetwork on the first button and scanForPrinters on the second. Show configuration errors to the app integrator, and allow the ordinary scan path where it is supported when the optional step is unavailable.

### Rust

~~~rust
use allblue::{ALLBlue, AccessRequest, Result};

fn enable_local_network() -> Result<allblue::AccessResult> {
    ALLBlue::request_access(AccessRequest::local_network())
}
~~~

### C

~~~c
#include <allblue/allblue.h>

allblue_status_t request_local_network(int32_t *state) {
    allblue_access_request_t request = {0};
    request.struct_size = sizeof(request);
    request.operation = ALLBLUE_ACCESS_LOCAL_NETWORK;
    allblue_access_result_t *result = NULL;
    allblue_status_t status = allblue_request_access(&request, &result);
    if (status == ALLBLUE_OK) {
        *state = allblue_access_result_status(result);
        allblue_access_result_free(result);
    }
    return status;
}
~~~

### C++

~~~cpp
#include <allblue/allblue.hpp>

auto enable_local_network() {
    return allblue::ALLBlue::request_access_nothrow(allblue::AccessRequest::local_network());
}
~~~

### Swift

~~~swift
import ALLBlue

func enableLocalNetwork() async throws -> AccessStatus {
    try await ALLBlue.requestAccess(.localNetwork).status
}
~~~

### Go

~~~go
import (
    "context"
    "github.com/fewensa/allblue/go"
)

func enableLocalNetwork(ctx context.Context) (allblue.AccessState, error) {
    result, err := allblue.RequestAccess(ctx, allblue.LocalNetworkAccessRequest())
    if err != nil {
        return allblue.AccessUnknown, err
    }
    defer result.Close()
    return result.Status, nil
}
~~~

### Python

~~~python
from allblue import AccessRequest, request_access_async

async def enable_local_network():
    result = await request_access_async(AccessRequest.local_network())
    return result.status
~~~

### TypeScript

~~~ts
import { AccessRequest, ALLBlue } from "@allbluex/node";

export async function enableLocalNetwork(signal?: AbortSignal) {
  return ALLBlue.requestAccess(AccessRequest.localNetwork(), signal ? { signal } : {});
}
~~~

The Web and MiniApp packages expose the same selector and return Unsupported.

### Java

~~~java
import io.allblue.android.ALLBlueAndroid;
import io.allblue.core.AccessRequest;
import io.allblue.core.AccessResult;
import java.util.concurrent.CompletableFuture;

class PrinterSetup {
    static CompletableFuture<AccessResult> enableLocalNetwork() {
        return ALLBlueAndroid.requestAccessAsync(AccessRequest.localNetwork());
    }
}
~~~

Use the Android facade after registering the Activity. Desktop Java uses the same request with io.allblue.java.ALLBlue.

### Kotlin/JVM

~~~kotlin
import io.allblue.core.AccessRequest
import io.allblue.kotlin.ALLBlue

suspend fun enableLocalNetwork() = ALLBlue.requestAccess(AccessRequest.localNetwork())
~~~

In an Android app, initialize the ALLBlue Android host and attach the Activity before calling the suspend API.

### .NET

~~~csharp
using AllBlue;

static async Task<AccessStatus> EnableLocalNetworkAsync(CancellationToken ct)
{
    using var result = await ALLBlue.RequestAccessAsync(AccessRequest.LocalNetwork(), ct: ct);
    return result.Status;
}
~~~

### Zig

~~~zig
const allblue = @import("allblue");

fn enableLocalNetwork() !allblue.AccessStatus {
    const result = try allblue.ALLBlue.requestAccess(.local_network);
    defer result.deinit();
    return result.status;
}
~~~

Use each SDK's matching accessStatus entrypoint with the same request when the screen only needs a silent status. For physical verification, test first use, grant, denial, and re-enabling in Settings separately from CI and simulator results. For Android, also exercise a missing manifest declaration, missing Activity, and API 37 with both a current and older app target.
