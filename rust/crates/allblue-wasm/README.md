![ALLBlue — Where All Four Seas of Hardware I/O Meet](https://raw.githubusercontent.com/fewensa/allblue/main/docs/assets/allblue-banner.jpg)

# allblue-wasm

[![License: MIT](https://img.shields.io/badge/License-MIT-0969da.svg)](https://github.com/fewensa/allblue/blob/main/LICENSE)
[![MSRV: 1.83+](https://img.shields.io/badge/Rust-1.83%2B-dea584.svg)](https://github.com/fewensa/allblue/blob/main/rust/Cargo.toml)
[![Target: wasm32](https://img.shields.io/badge/target-wasm32--unknown--unknown-2da44e.svg)](https://github.com/fewensa/allblue/blob/main/rust/crates/allblue-wasm/Cargo.toml)

> **ALLBlue Marine Codename — Surface Current (Lightweight WebAssembly Core)**: Brings ALLBlue's deterministic Broadcast-Tee ring buffers, dynamic MTU slicer, and `IvtFf03` / `CustomFlow` credit state machine into Web Bluetooth, WebUSB, and Web Serial.

`allblue-wasm` is the zero-dependency, runtime-free protocol state machine shared by `@allbluex/web` (TypeScript/JavaScript) and `allblue` for Flutter/Dart Web, ensuring browser transports obey the exact same Track A / Track B and flow-control semantics as native OS builds.

---

## Platform & Capability Support

| Capability | Web (`wasm32`) | Android | iOS | macOS | Windows | Linux |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| Linear-Memory C-ABI Exports *(`allblue_wasm_*`)* | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Safe Rust `WasmChannelEngine` *(`rlib` for Host Tests)* | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Broadcast-Tee Track A Watchers & Track B Ring | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Write-Slice Stepper *(`SinglePacket` / `Chunked`)* | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Credit & Peer-MTU Ledger *(`IvtFf03` & `CustomFlow`)* | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Direct OS Hardware Syscalls *(Delegated to W3C Host APIs)* | — | — | — | — | — | — |

---

## Design, Safety & Minimal Binary Footprint

- **Zero External Crate Dependencies**: `Cargo.toml` has **no** `[dependencies]` — no `wasm-bindgen` glue bloat, no async runtime, and no allocator wrappers.
- **`unsafe_code = "deny"`**: `engine`, `flow`, `ring`, and `types` are 100% safe Rust; only `abi.rs` uses narrow, documented `unsafe` blocks for flat linear-memory pointer slicing.
- **Dual Crate Type (`["cdylib", "rlib"]`)**: Compiles to a compact, lightweight `allblue_wasm.wasm` module (`WASM_ABI_VERSION == 1`) for `WebAssembly.instantiate`, and links natively as a safe Rust `rlib` (`WasmChannelEngine`) for deterministic unit testing.

---

## Building `allblue_wasm.wasm`

```sh
cargo build --manifest-path rust/Cargo.toml \
  --target wasm32-unknown-unknown \
  -p allblue-wasm \
  --profile release-ffi

wasm-opt -Oz \
  rust/target/wasm32-unknown-unknown/release-ffi/allblue_wasm.wasm \
  -o allblue_wasm.wasm
```

---

## Linear-Memory Host Protocol & Write-Slice Stepper

Because browser W3C APIs (`BluetoothRemoteGATTCharacteristic`, `USBDevice`, `SerialPort`) are Promise-driven on a single JS thread, `WasmChannelEngine` exposes a synchronous **write-slice stepper** (`plan_next_write_slice`) paired with decoupled `DropOldest` Track A and Track B byte rings:

```mermaid
flowchart LR
    W3CRX["W3C Inbound Events<br/>GATT characteristicvaluechanged<br/>WebUSB transferIn · Web Serial"]
    PUSH["allblue_wasm_push_inbound_data()<br/>allblue_wasm_push_flow_control()"]
    TB["Track B Ring (64 KiB)<br/>try_read / clear_read_buffer"]
    TA["Track A Watchers (watcher_id)<br/>open_watcher / watcher_try_read"]
    PLAN["plan_next_write_slice()<br/>0 = Done · 1 = SendSlice(start, end)<br/>2 = WaitBackpressure · 3 = WaitCredit"]
    W3CTX["Host W3C Write Promise<br/>-> consume_write_slice() on OK<br/>-> refund_write_credit() on error"]

    W3CRX --> PUSH
    PUSH --> TB
    PUSH --> TA
    PLAN --> W3CTX --> PLAN
```

---

## Exported Linear-Memory ABI (`26` `extern "C"` Functions)

| Category | Exported WASM Symbols |
| :--- | :--- |
| **Version & Linear Memory** | `allblue_wasm_abi_version`, `allblue_wasm_alloc`, `allblue_wasm_dealloc` |
| **Engine Lifecycle & State** | `allblue_wasm_engine_new`, `allblue_wasm_engine_free`, `allblue_wasm_state`, `allblue_wasm_set_disconnected` |
| **Transport Pacing Config** | `allblue_wasm_set_max_packet_size`, `allblue_wasm_set_override_chunk_size`, `allblue_wasm_set_write_ready` |
| **Inbound & Flow Frames** | `allblue_wasm_push_inbound_data`, `allblue_wasm_push_flow_control`, `allblue_wasm_configure_custom_flow`, `allblue_wasm_apply_custom_flow_delta`, `allblue_wasm_clear_custom_flow` |
| **Outbound Write Planner** | `allblue_wasm_plan_next_write_slice`, `allblue_wasm_consume_write_slice`, `allblue_wasm_refund_write_credit` |
| **Track B (Pull Ring)** | `allblue_wasm_try_read`, `allblue_wasm_clear_read_buffer`, `allblue_wasm_buffered_len`, `allblue_wasm_dropped_inbound_bytes` |
| **Track A (Push Watchers)** | `allblue_wasm_open_watcher`, `allblue_wasm_watcher_try_read`, `allblue_wasm_watcher_buffered_len`, `allblue_wasm_close_watcher` |

---

## Usage Examples

### Safe Rust `rlib` Usage (`WasmChannelEngine`)

```rust
use allblue_wasm::{WasmChannelEngine, WriteMode, WriteStep};

let mut engine = WasmChannelEngine::new(64 * 1024, WriteMode::IvtFf03 as i32);
engine.set_max_packet_size(244);
engine.set_write_ready(true);

// Open a Track A watcher before pushing inbound bytes
let watcher_id = engine.open_watcher(0);
engine.push_inbound_data(b"OK\r\n");

// Track B clear_read_buffer never disturbs open Track A watchers
engine.clear_read_buffer();
let mut watched = [0u8; 4];
assert_eq!(engine.watcher_try_read(watcher_id, &mut watched), 4);
assert_eq!(&watched, b"OK\r\n");

// Feed an IVT FF03 frame: [0x01, +2 credits] and [0x02, 180-byte LE peer MTU]
engine.push_flow_control(&[0x01, 0x02]);
engine.push_flow_control(&[0x02, 180, 0x00]);

let payload = [0xABu8; 300];
let step = engine.plan_next_write_slice(payload.len(), 0, WriteMode::Default as i32);
assert_eq!(step, WriteStep::SendSlice { start: 0, end: 180 });
engine.consume_write_slice();
engine.close_watcher(watcher_id);
```

### Browser Host Write-Planner Loop (`WebAssembly.instantiate`)

```ts
// Given instantiated exports `wasm` and an initialized `engine` pointer:
const outPtr = wasm.allblue_wasm_alloc(8); // two u32 slots: [out_start, out_end]
try {
  let offset = 0;
  while (true) {
    const step = wasm.allblue_wasm_plan_next_write_slice(
      engine, payload.byteLength, offset, 0, outPtr, outPtr + 4,
    );
    if (step === 0) break; // STEP_DONE
    if (step === 1) {      // STEP_SEND_SLICE
      const view = new Uint32Array(wasm.memory.buffer, outPtr, 2);
      const slice = payload.subarray(view[0], view[1]);
      try {
        await gattChar.writeValueWithoutResponse(slice);
        wasm.allblue_wasm_consume_write_slice(engine);
        offset = view[1];
      } catch (err) {
        wasm.allblue_wasm_refund_write_credit(engine);
        throw err;
      }
    } else if (step === 2 || step === 3) {
      await waitForReadinessOrFlowCredit(); // STEP_WAIT_BACKPRESSURE / STEP_WAIT_CREDIT
    } else {
      throw new Error(`WASM write planner error: ${step}`);
    }
  }
} finally {
  wasm.allblue_wasm_dealloc(outPtr, 8);
}
```

## License

Released under the [MIT License](https://github.com/fewensa/allblue/blob/main/LICENSE).
