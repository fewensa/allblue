# Hosted Classic pairing fixture

Set `ALLBLUE_LIB_DIR` to an integrated Linux build of the native libraries.
Run each SDK in a fresh process. The fixture models exact device IDs, an
already-paired device, a host-owned unsupported case, and scoped PIN,
confirmation and display prompts. It supports noninteractive reconnect to a
fixture-approved ID when `ALLBLUE_PAIRING_PEER_CASES=1`. Reconnect uses a native
loopback channel. Physical BlueZ, WinRT, IOBluetooth, Android and iOS acceptance
is tracked separately.

```sh
export PAIRING_NATIVE="$ALLBLUE_LIB_DIR" ALLBLUE_PAIRING_PEER_CASES=1
run=tests/sdk-contract/fixtures/with-classic-pairing.sh

"$run" bash -c 'cd go; CGO_LDFLAGS="-L$PAIRING_NATIVE -Wl,-rpath,$PAIRING_NATIVE" LD_PRELOAD="$ALLBLUE_LIB_DIR/liballblue.so" go test -p 2 -run TestClassicPairing .'
PYTHONPATH="$PWD/python/allblue/src" "$run" python -m pytest -q python/allblue/tests/test_pairing.py
"$run" dotnet test dotnet/tests/ALLBlue.Tests/ALLBlue.Tests.csproj --maxcpucount:2 --filter FullyQualifiedName~PairingTests
"$run" bash -c 'LD_PRELOAD="$ALLBLUE_LIB_DIR/liballblue.so" ALLBLUE_LIB_DIR="$PAIRING_NATIVE" swift test --jobs 2 --filter PairingTests'
"$run" bash -c 'LD_PRELOAD="$ALLBLUE_LIB_DIR/liballblue.so" zig test -lc -L "$PAIRING_NATIVE" -rpath "$PAIRING_NATIVE" -lallblue --test-filter pairing --dep allblue -Mroot=zig/tests/allblue.zig -I c/include -Mallblue=zig/src/root.zig'
```
