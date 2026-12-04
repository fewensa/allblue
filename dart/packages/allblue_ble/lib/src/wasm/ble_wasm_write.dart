part of 'ble_wasm_channel.dart';

extension _BleWasmWriter on BleWasmChannel {
  Future<void> _writeSerialized(
      Uint8List data, WriteMode mode, WriteProgress progress) async {
    _requireOpen();
    var offset = 0;
    var effectiveMode = mode == WriteMode.defaultMode ? writeMode : mode;
    final stall = Stopwatch()..start();
    final slotPtr = _wasm.allblueWasmAlloc(8);
    try {
      while (true) {
        progress.check();
        if (_closed || _engine == 0) {
          throw const ALLBlueDisconnectedException('Channel is closed');
        }
        final step = _wasm.allblueWasmPlanNextWriteSlice(
          _engine,
          data.length,
          offset,
          effectiveMode.code,
          slotPtr,
          slotPtr + 4,
        );
        if (step == BleWasmStep.done) {
          return;
        }
        if (step < 0) {
          throw ALLBlueException.fromStatus(
            step,
            'WASM write planner returned status $step',
          );
        }
        if (step == BleWasmStep.waitBackpressure ||
            step == BleWasmStep.waitCredit) {
          final waiter = Completer<void>();
          _writeWaiters.add(waiter);
          try {
            final limit = writeStallTimeout;
            if (limit == null) {
              await waiter.future;
            } else {
              await waiter.future.timeout(limit - stall.elapsed);
            }
          } on TimeoutException {
            if (step == BleWasmStep.waitCredit &&
                effectiveMode == WriteMode.ivtFf03 &&
                ivtFallbackOnCreditTimeout) {
              effectiveMode = WriteMode.chunked;
              stall.reset();
            } else {
              throw const ALLBlueTimeoutException('BLE write stalled');
            }
          } finally {
            _writeWaiters.remove(waiter);
          }
          continue;
        }
        if (step == BleWasmStep.sendSlice) {
          final start = _wasm.readU32(slotPtr);
          final end = _wasm.readU32(slotPtr + 4);
          final slice =
              Uint8List.fromList(Uint8List.sublistView(data, start, end));
          try {
            await progress.sendFrame(slice, trackedDriver, _driver.sendFrame);
          } on Object {
            if (!_closed && _engine != 0) {
              _wasm.allblueWasmRefundWriteCredit(_engine);
            }
            rethrow;
          }
          if (!_closed && _engine != 0) {
            _wasm.allblueWasmConsumeWriteSlice(_engine);
          }
          offset = end;
          if (offset < data.length && interChunkDelay > Duration.zero) {
            final wait = Completer<void>();
            _pacing = wait;
            final timer = Timer(interChunkDelay, wait.complete);
            await wait.future;
            timer.cancel();
            _pacing = null;
          }
          stall.reset();
        }
      }
    } finally {
      if (_engine != 0) {
        _wasm.allblueWasmDealloc(slotPtr, 8);
      }
    }
  }

}
