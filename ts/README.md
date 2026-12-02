# ALLBlue TypeScript SDK

`@allbluex/core` defines the transport, device, channel and error contracts.
`@allbluex/node` opens native channels through the ABI v1 shared library and a Node-API v8 addon. The `allbluex` package selects the Node.js or browser implementation. Both packages support ECMAScript modules and CommonJS.

## Build and test

From the repository root, build the shared library, then install and build the workspace. The addon build needs CMake, a C11 compiler, and the headers from the Node installation. Set `NODE_INCLUDE_DIR` if those headers are installed separately. Windows also needs the Node import library on the CMake library search path.

```sh
export CARGO_BUILD_JOBS=4
(cd rust && cargo build --release -p allblue-ffi)
export ALLBLUE_LIB_DIR="$PWD/rust/target/release"
cd ts
pnpm install --frozen-lockfile
pnpm build
pnpm typecheck
pnpm test
```

The tests use Node 24 for native `await using` syntax. The Linux serial test uses Python 3 to open a real pseudoterminal.

## Open a serial channel

```ts
import { ALLBlue } from "@allbluex/node";

await using channel = await ALLBlue.open({ transport: "serial", path: "/dev/ttyUSB0", baudRate: 115200 });
await channel.write(Uint8Array.of(0x10, 0x04, 0x01));
const reply = await channel.readExact(1, { timeoutMs: 2000 });
```

Each `watch()` subscription receives its own copy of incoming packets. Reading or clearing the channel buffer affects only pull reads. Cancel a reader or abort its signal to unregister that subscription. Aborting an in-flight read or write closes its channel to interrupt the native operation. Pre-aborted operations leave the channel available. A custom flow parser runs synchronously on the JavaScript thread and returns a credit or MTU decision.

## Native library resolution

The Node.js and HID packages load the Node-API v8 addon from `prebuilds/<platform>-<arch>/` when available, with the local addon in `build/` as a fallback.

An explicit `ALLBLUE_LIB_DIR` takes precedence and accepts both release names and Cargo's `_ffi` names. Set `ALLBLUE_BUILD_FROM_SOURCE=1` in a checkout to compile the release-ffi profile from cached Cargo dependencies. Otherwise the resolver verifies the library against the shared cache's `.complete` marker. On a miss it locks the target, downloads the release archive and checks its pinned SHA-256 before extraction and atomic publication.

`ALLBLUE_CACHE_DIR` overrides the cache location. `ALLBLUE_OFFLINE=1` disables downloads. `ALLBLUE_MIRROR_URL` changes the release base URL. Until release hashes are populated, use a local library, source build, or verified warm cache.
