# Observe an ALLBlue Wi-Fi hotspot session

Keep the session returned by ALLBlue when your app joins a printer or other device hotspot. Watch that session to update the UI before the app needs a TCP or UDP channel.

| State | Meaning |
| --- | --- |
| Connected | The host confirmed the original association. |
| Unknown | The host could not confirm the association. Wi-Fi metadata can be hidden or a read can fail temporarily. A later observation can return Connected. |
| Lost | The host confirmed that the association ended or was replaced. The watch emits Lost once and ends. Join again to create a new session. |

A watch takes a fresh observation and delivers changes. Each watch can be cancelled independently. When the last watch stops, ALLBlue stops observing until another watch starts. Closing the session completes its watches. A watch does not open a socket, change process routing, or keep the session open. A confirmed association does not establish that the printer is reachable.

## SDK and host support

| SDK | Supported hosts for explicit session observation | Other shipped runtimes |
| --- | --- | --- |
| Rust, C, C++, Zig | Linux with NetworkManager, Windows with WLAN support, macOS with CoreWLAN, iOS/iPadOS 14+ and Android 10+ with the ALLBlue Android bridge | A native build without network support reports Unsupported. |
| Swift | macOS and iOS/iPadOS 14+ using the native SDK | Requires the platform Wi-Fi capabilities used to join. |
| Dart / Flutter | Native Linux, Windows, macOS, iOS/iPadOS 14+ and Flutter Android 10+ | Dart Web rejects hotspot connect with Unsupported. |
| Go, Python, TypeScript Node, .NET | Linux, Windows and macOS with their native ALLBlue libraries | Standard packages target desktop hosts. An SDK can also use its native binding when the runtime embeds the applicable native library and platform bridge. |
| Java and Kotlin/JVM | Linux, Windows, macOS and Android 10+ with the initialized ALLBlue Android bridge | Desktop JVM packages do not provide an iOS host. |
| TypeScript Web | None | Browser hotspot connect rejects with UnsupportedError. |
| TypeScript MiniApp | A host with usable Wi-Fi join and `getConnectedWifi` APIs, including applicable Wx, Uni, Taro and custom adapters | A join-only host reports UnsupportedError when the watch starts. Hidden identity reports Unknown. |

On iOS, enable Hotspot Configuration and Access WiFi Information for the signed host. Apple applies its normal eligibility rules when apps read Wi-Fi identity. If the identity is absent, ALLBlue uses the original binding's independently observed disappearance as evidence of loss. For location usage text and separate LAN access requirements, see [Apple platform requirements](APPLE_PLATFORM_REQUIREMENTS.md).

On Android, initialize ALLBlue with the host's Android context. Declare `ACCESS_NETWORK_STATE`, `CHANGE_NETWORK_STATE`, `ACCESS_WIFI_STATE` and `CHANGE_WIFI_STATE` as appropriate for the app. Follow Android's Wi-Fi runtime permission rules. On Android 13 and later, request `NEARBY_WIFI_DEVICES` for applicable nearby Wi-Fi operations. On older versions and for APIs that require it, grant location permission and enable location services. Android tracks the `Network` selected by the request independently of the default network. Use `ALLBlueAndroid.connectHotspot` in Java/Kotlin Android apps or the Flutter plugin in Flutter. [Android Wi-Fi permissions](https://developer.android.com/develop/connectivity/wifi/wifi-permissions)

## Observe from a screen or task

These examples take a printer SSID or an existing explicit ALLBlue session. Set the security and passphrase in the config when the printer requires them. Use the existing session binding for any subsequent ALLBlue TCP or UDP open.

### Rust

```rust
use allblue_net::{SsidMatch, WifiHotspot, WifiHotspotConfig};
use std::time::Duration;

fn show_first_state(ssid: String) -> allblue_core::Result<()> {
    let mut session = WifiHotspot::connect(WifiHotspotConfig::new(SsidMatch::Exact(ssid)))?;
    let watch = session.watch_state()?;
    if let Some(state) = watch.next(Duration::from_secs(8))? {
        println!("{state:?}");
    }
    watch.cancel();
    session.close()
}
```

### C and C++

```c
#include <allblue/allblue.h>
#include <stdio.h>

allblue_status_t show_first_state(const allblue_wifi_session_t *session) {
    allblue_wifi_state_watch_t *watch = NULL;
    allblue_status_t status = allblue_wifi_session_watch_state(session, &watch);
    if (status != ALLBLUE_OK) return status;
    int32_t state = -1;
    status = allblue_wifi_state_next(watch, 8000, &state);
    if (status == ALLBLUE_OK && state >= 0) printf("State %d\n", (int)state);
    allblue_wifi_state_cancel(watch);
    allblue_wifi_state_free(watch);
    return status;
}
```

```cpp
#include <allblue/allblue.hpp>
#include <iostream>

void show_first_state(const allblue::WifiHotspotSession& session) {
    auto watch = session.watch_state();
    if (auto state = watch.next(8000)) std::cout << static_cast<int>(*state) << '\n';
    watch.cancel();
}
```

For C and C++, a read with timeout zero polls the queue. TIMEOUT means no transition is ready. A successful read with state -1 in C or an empty optional in C++ means the subscription ended. Cancel wakes blocked readers. Release the handle after those calls return.

### Swift

```swift
import ALLBlue

func observePrinter(_ session: WifiHotspotSession) -> Task<Void, Error> {
    Task {
        for try await state in session.watchState() { print(state) }
    }
}
// On screen exit, cancel the returned task and call try session.close().
```

### Dart / Flutter

```dart
import 'dart:async';
import 'package:allblue_core/allblue_core.dart';

StreamSubscription<WifiHotspotState> observePrinter(
  WifiHotspotSession session,
  void Function(WifiHotspotState) showState,
  void Function(Object) showError,
) => session.watchState().listen(showState, onError: showError);

Future<void> leavePrinter(WifiHotspotSession session,
    StreamSubscription<WifiHotspotState> watch) async {
  try { await watch.cancel(); } finally { await session.close(); }
}
```

### Go

```go
package printer

import (
    "context"
    "fmt"

    "github.com/fewensa/allblue/go"
)

func observePrinter(ctx context.Context, session *allblue.WifiHotspotSession) error {
    ctx, cancel := context.WithCancel(ctx)
    defer cancel()
    states, err := session.WatchState(ctx)
    if err != nil { return err }
    for state := range states { fmt.Println(state) }
    return nil
}
```

### Python

```python
from allblue import AsyncWifiHotspot, WifiHotspotConfig

async def observe_printer(config: WifiHotspotConfig) -> None:
    async with await AsyncWifiHotspot.connect(config) as session:
        async with session.watch_state() as watch:
            async for state in watch:
                print(state.name)
```

The synchronous SDK supports `with session.watch_state() as watch` and a regular `for` loop.

### TypeScript

```typescript
import { WifiHotspot } from "@allbluex/node";

async function observePrinter(ssid: string, signal: AbortSignal) {
  const session = await WifiHotspot.connect({ ssid, signal });
  const reader = session.watchState({ signal }).getReader();
  try {
    for (;;) {
      const item = await reader.read();
      if (item.done) return;
      console.log(item.value);
    }
  } finally {
    try { await reader.cancel(); }
    finally {
      reader.releaseLock();
      await session.close();
    }
  }
}
```

In a MiniApp, use `new MiniAppWifiHotspot()` from `@allbluex/miniapp` in place of the Node helper. The returned session has the same watch API. In Web, import `WifiHotspot` from `@allbluex/web` and handle `UnsupportedError` from `connect` to direct the user to the browser or device network settings.

### Java

```java
import io.allblue.core.WatchSubscription;
import io.allblue.core.WifiHotspotSession;

final class PrinterWatch {
    static WatchSubscription observe(WifiHotspotSession session) {
        return session.watchState(System.out::println);
    }
}
// Keep the subscription while the screen is active, then close it and the session.
```

### Kotlin/JVM

```kotlin
import io.allblue.core.WifiHotspotSession
import io.allblue.kotlin.watchState

suspend fun observePrinter(session: WifiHotspotSession) {
    session.watchState().collect { println(it) }
}
// Cancel the coroutine that collects the flow when leaving the screen.
```

### .NET

```csharp
using AllBlue;

static async Task ObservePrinter(WifiHotspotSession session, CancellationToken stop)
{
    await foreach (var state in session.WatchStateAsync(stop))
        Console.WriteLine(state);
}
```

### Zig

```zig
const allblue = @import("allblue");
const std = @import("std");

pub fn showFirstState(session: *const allblue.WifiHotspotSession) !void {
    const watch = try session.watchState();
    defer watch.deinit();
    defer watch.cancel();
    if (try watch.next(8000)) |state| std.debug.print("{s}\n", .{ @tagName(state) });
}
```
