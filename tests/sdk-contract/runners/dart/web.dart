import 'dart:js_interop';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';
import 'package:allblue_ble/allblue_ble.dart';
import 'package:allblue_ble/src/web/ble_web_interop.dart' as interop;
import 'package:allblue_hid/allblue_hid.dart';

import 'runner.dart';

@JS('contractWasm')
external JSUint8Array get wasmBytes;
@JS('contractText')
external String get transcript;
@JS('contractInit')
external void initialize(int mtu, bool fallback, bool hid, bool features);
@JS('contractControl')
external void controlPeer(String op, JSArray<JSString> args);
@JS('contractSend')
external JSPromise<JSNumber> sendToPeer(JSUint8Array bytes);
@JS('contractListen')
external void listenPeer(
  JSFunction rx,
  JSFunction flow,
  JSFunction ready,
  JSFunction disconnect,
);
@JS('contractDone')
external void done(String? error);

class FrameDriver implements BleWebFrameDriver {
  FrameDriver(this.maxPacketSize);
  @override
  final int maxPacketSize;
  @override
  Future<void> sendFrame(Uint8List frame) async {
    final status = (await sendToPeer(frame.toJS).toDart).toDartInt;
    if (status != 0)
      throw ALLBlueException.fromStatus(status, 'GATT write failed');
  }

  @override
  Future<void> close() async {}
}

class BrowserPeer implements Peer {
  BrowserPeer(this.wasm);
  final BleWasmAbi wasm;
  @override
  Future<ALLBlueChannel> open(
    int capacity,
    int mode,
    int mtu,
    bool fallback,
  ) async {
    initialize(mtu, fallback, false, false);
    if (fallback) {
      return interop
          .createBrowserBleWebDriver(wasm)
          .open(
            BleEndpoint(
              deviceId: 'contract',
              profile: BleProfile.ivtFf00,
              writeMode: WriteMode.fromCode(mode),
              overrideChunkSize: mtu,
              ringCapacity: capacity,
            ),
          );
    }
    final channel = BleWasmChannel(
      wasm: wasm,
      driver: FrameDriver(mtu),
      ringCapacity: capacity,
      writeMode: WriteMode.fromCode(mode),
    );
    listenPeer(
      ((JSUint8Array b) => channel.pushInboundData(b.toDart)).toJS,
      ((JSUint8Array b) => channel.pushFlowControl(b.toDart)).toJS,
      channel.setWriteReady.toJS,
      channel.notifyDisconnected.toJS,
    );
    return channel;
  }

  @override
  Future<ALLBlueHidDevice> openHid(int features) async {
    initialize(0, false, true, features != 0);
    return ALLBlueHidDevice.open((await ALLBlueHidDevice.devices()).single);
  }

  @override
  Future<void> control(String op, List<String> a) async {
    controlPeer(op, a.map((s) => s.toJS).toList().toJS);
    // Browser input and HID broadcasts deliver asynchronously.
    await Future<void>.delayed(Duration.zero);
  }

  @override
  Future<void> waitForWifiJoin() => throw UnsupportedError('Native Wi-Fi join is unavailable');
  @override
  void join() {}
  @override
  void free() {}
}

Future<void> main() async {
  try {
    final wasm = await interop.loadBleWasmAbi(wasmBytes.toDart);
    await run('dart-web', transcript, () => BrowserPeer(wasm));
    done(null);
  } catch (error, stack) {
    done('$error\n$stack');
  }
}
