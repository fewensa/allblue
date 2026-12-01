# allblue_core

Core Dart and Flutter FFI runtime, Native Assets build hook (`hook/build.dart`),
unified 11-member `ALLBlueChannel` contract, and typed device/endpoint models
for ALLBlue.

## Features

- Native Assets 4-step SHA-256 binary resolver (`ALLBLUE_LIB_DIR`,
  `ALLBLUE_BUILD_FROM_SOURCE`, warm `.complete` cache, and pinned release
  downloads).
- Non-blocking worker-isolate FFI execution against `c/include/allblue/allblue.h`.
- Broadcast-Tee Track A (`watch()`, `watchState()`) and Track B (`read()`,
  `readExact()`, `tryRead()`, `clearReadBuffer()`) isolation via
  `NativeCallable.listener` doorbells.
- Pluggable write flow control including `WriteMode.ivtFf03` and
  `WriteMode.customFlow` (`1000`).
