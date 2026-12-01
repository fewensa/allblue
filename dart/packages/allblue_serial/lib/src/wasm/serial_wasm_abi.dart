import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';

/// Expected linear-memory ABI version exported by `allblue_wasm.wasm`.
const int kSerialWasmAbiVersion = 1;

/// Non-negative result tags returned by `allblue_wasm_plan_next_write_slice`.
abstract final class SerialWasmStep {
  static const int done = 0;
  static const int sendSlice = 1;
  static const int waitBackpressure = 2;
  static const int waitCredit = 3;
}

/// Exact 26-symbol linear-memory C-ABI contract exported by `allblue_wasm.wasm`.
abstract interface class SerialWasmAbi {
  Uint8List readMemory(int ptr, int len);
  void writeMemory(int ptr, Uint8List data);
  int readU32(int ptr);

  int allblueWasmAbiVersion();
  int allblueWasmAlloc(int len);
  void allblueWasmDealloc(int ptr, int len);
  int allblueWasmEngineNew(int ringCapacity, int writeMode);
  void allblueWasmEngineFree(int engine);
  void allblueWasmSetOverrideChunkSize(int engine, int overrideChunkSize);
  void allblueWasmSetWriteReady(int engine, int ready);
  void allblueWasmSetMaxPacketSize(int engine, int maxPacketSize);
  void allblueWasmSetDisconnected(int engine);
  int allblueWasmState(int engine);
  void allblueWasmPushInboundData(int engine, int ptr, int len);
  void allblueWasmPushFlowControl(int engine, int ptr, int len);
  void allblueWasmConfigureCustomFlow(
    int engine,
    int initialCredits,
    int initialMtu,
  );
  void allblueWasmClearCustomFlow(int engine);
  void allblueWasmApplyCustomFlowDelta(
    int engine,
    int creditDelta,
    int newMtu,
  );
  int allblueWasmPlanNextWriteSlice(
    int engine,
    int totalPayloadLen,
    int currentOffset,
    int modeOverride,
    int outStartPtr,
    int outEndPtr,
  );
  void allblueWasmConsumeWriteSlice(int engine);
  int allblueWasmRefundWriteCredit(int engine);
  int allblueWasmTryRead(int engine, int outPtr, int outCap);
  void allblueWasmClearReadBuffer(int engine);
  int allblueWasmBufferedLen(int engine);
  int allblueWasmDroppedInboundBytes(int engine);
  int allblueWasmOpenWatcher(int engine, int capacity);
  int allblueWasmWatcherTryRead(
    int engine,
    int watcherId,
    int outPtr,
    int outCap,
  );
  int allblueWasmWatcherBufferedLen(int engine, int watcherId);
  void allblueWasmCloseWatcher(int engine, int watcherId);
}

final class _SerialRing {
  _SerialRing(int capacity)
      : _buf = Uint8List(capacity <= 0 ? 65536 : capacity);

  final Uint8List _buf;
  int _head = 0;
  int _len = 0;
  int dropped = 0;

  int get length => _len;

  void push(Uint8List data) {
    final cap = _buf.length;
    for (var i = 0; i < data.length; i++) {
      if (_len == cap) {
        _head = (_head + 1) % cap;
        _len--;
        dropped++;
      }
      _buf[(_head + _len) % cap] = data[i];
      _len++;
    }
  }

  int tryRead(Uint8List out) {
    final cap = _buf.length;
    final count = _len < out.length ? _len : out.length;
    for (var i = 0; i < count; i++) {
      out[i] = _buf[_head];
      _head = (_head + 1) % cap;
      _len--;
    }
    return count;
  }

  void clear() {
    _head = 0;
    _len = 0;
  }
}

final class _SerialLedger {
  int credits = 0;
  int? mtu;

  void apply(int delta, int newMtu) {
    final next = credits + delta;
    credits = next < 0 ? 0 : next;
    if (newMtu > 0) {
      mtu = newMtu;
    }
  }
}

final class _SerialEngine {
  _SerialEngine(int ringCapacity, this.defaultModeRaw)
      : trackB = _SerialRing(ringCapacity);

  final int defaultModeRaw;
  final _SerialRing trackB;
  final Map<int, _SerialRing> watchers = <int, _SerialRing>{};
  int nextWatcherId = 1;
  int state = ConnectionState.connected.code;
  bool writeReady = true;
  int maxPacketSize = 1024;
  int? overrideChunkSize;
  final _SerialLedger ivt = _SerialLedger();
  _SerialLedger? custom;
  int customGeneration = 0;
  int? reservedMode;
  int reservedGeneration = 0;
}

/// Pure-Dart linear-memory reference implementation of [SerialWasmAbi] for VM tests.
final class SerialInMemoryWasmAbi implements SerialWasmAbi {
  SerialInMemoryWasmAbi({int initialMemoryBytes = 256 * 1024})
      : _memory = Uint8List(initialMemoryBytes);

  Uint8List _memory;
  int _bump = 16;
  int _nextId = 1;
  final Map<int, _SerialEngine> _engines = <int, _SerialEngine>{};

  void _grow(int needed) {
    if (needed <= _memory.length) {
      return;
    }
    var size = _memory.length * 2;
    while (size < needed) {
      size *= 2;
    }
    final next = Uint8List(size)..setRange(0, _memory.length, _memory);
    _memory = next;
  }

  @override
  Uint8List readMemory(int ptr, int len) => len == 0
      ? Uint8List(0)
      : Uint8List.fromList(Uint8List.sublistView(_memory, ptr, ptr + len));

  @override
  void writeMemory(int ptr, Uint8List data) {
    if (data.isEmpty) {
      return;
    }
    _grow(ptr + data.length);
    _memory.setRange(ptr, ptr + data.length, data);
  }

  @override
  int readU32(int ptr) =>
      ByteData.sublistView(_memory).getUint32(ptr, Endian.little);

  void _writeU32(int ptr, int value) {
    _grow(ptr + 4);
    ByteData.sublistView(_memory).setUint32(ptr, value, Endian.little);
  }

  @override
  int allblueWasmAbiVersion() => kSerialWasmAbiVersion;

  @override
  int allblueWasmAlloc(int len) {
    if (len <= 0) {
      return 1;
    }
    final aligned = (_bump + 7) & ~7;
    _grow(aligned + len);
    _bump = aligned + len;
    return aligned;
  }

  @override
  void allblueWasmDealloc(int ptr, int len) {
    if (ptr > 0 && len > 0 && ptr + len == _bump) {
      _bump = ptr;
    }
  }

  @override
  int allblueWasmEngineNew(int ringCapacity, int writeMode) {
    final id = _nextId++;
    _engines[id] = _SerialEngine(ringCapacity, writeMode);
    return id;
  }

  @override
  void allblueWasmEngineFree(int engine) => _engines.remove(engine);

  @override
  void allblueWasmSetOverrideChunkSize(int engine, int overrideChunkSize) {
    final e = _engines[engine];
    if (e != null) {
      e.overrideChunkSize = overrideChunkSize > 0 ? overrideChunkSize : null;
    }
  }

  @override
  void allblueWasmSetWriteReady(int engine, int ready) {
    final e = _engines[engine];
    if (e != null && e.state < ConnectionState.disconnecting.code) {
      e.writeReady = ready != 0;
    }
  }

  @override
  void allblueWasmSetMaxPacketSize(int engine, int maxPacketSize) {
    final e = _engines[engine];
    if (e != null) {
      e.maxPacketSize = maxPacketSize;
    }
  }

  @override
  void allblueWasmSetDisconnected(int engine) {
    final e = _engines[engine];
    if (e != null) {
      e.state = ConnectionState.disconnected.code;
      e.writeReady = false;
      e.reservedMode = null;
    }
  }

  @override
  int allblueWasmState(int engine) =>
      _engines[engine]?.state ?? ErrorCode.invalidArg.code;

  @override
  void allblueWasmPushInboundData(int engine, int ptr, int len) {
    final e = _engines[engine];
    if (e == null ||
        e.state >= ConnectionState.disconnecting.code ||
        len <= 0) {
      return;
    }
    final bytes = readMemory(ptr, len);
    e.trackB.push(bytes);
    for (final w in e.watchers.values) {
      w.push(bytes);
    }
  }

  @override
  void allblueWasmPushFlowControl(int engine, int ptr, int len) {
    final e = _engines[engine];
    if (e == null ||
        e.state >= ConnectionState.disconnecting.code ||
        len <= 0) {
      return;
    }
    final bytes = readMemory(ptr, len);
    if (bytes.length >= 2 && bytes[0] == 0x01) {
      e.ivt.apply(bytes[1], 0);
    } else if (bytes.length >= 3 && bytes[0] == 0x02) {
      final mtu = bytes[1] | (bytes[2] << 8);
      if (mtu > 0) {
        e.ivt.apply(0, mtu);
      }
    }
  }

  @override
  void allblueWasmConfigureCustomFlow(
    int engine,
    int initialCredits,
    int initialMtu,
  ) {
    final e = _engines[engine];
    if (e == null || e.state >= ConnectionState.disconnecting.code) {
      return;
    }
    e.customGeneration++;
    e.custom = _SerialLedger()
      ..credits = initialCredits
      ..mtu = initialMtu > 0 ? initialMtu : null;
  }

  @override
  void allblueWasmClearCustomFlow(int engine) {
    final e = _engines[engine];
    if (e != null) {
      e.customGeneration++;
      e.custom = null;
    }
  }

  @override
  void allblueWasmApplyCustomFlowDelta(
    int engine,
    int creditDelta,
    int newMtu,
  ) {
    final e = _engines[engine];
    if (e == null || e.state >= ConnectionState.disconnecting.code) {
      return;
    }
    e.custom?.apply(creditDelta, newMtu);
  }

  WriteMode? _resolve(_SerialEngine e, int overrideRaw) {
    try {
      final over = WriteMode.fromCode(overrideRaw);
      if (over != WriteMode.defaultMode) {
        return over;
      }
      final def = WriteMode.fromCode(e.defaultModeRaw);
      return def == WriteMode.defaultMode ? WriteMode.chunked : def;
    } on ArgumentError {
      return null;
    }
  }

  @override
  int allblueWasmPlanNextWriteSlice(
    int engine,
    int totalPayloadLen,
    int currentOffset,
    int modeOverride,
    int outStartPtr,
    int outEndPtr,
  ) {
    final e = _engines[engine];
    if (e == null || outStartPtr == 0 || outEndPtr == 0) {
      return ErrorCode.invalidArg.code;
    }
    if (e.state >= ConnectionState.disconnecting.code) {
      return ErrorCode.disconnected.code;
    }
    final mode = _resolve(e, modeOverride);
    if (mode == null || currentOffset < 0 || currentOffset > totalPayloadLen) {
      return ErrorCode.invalidArg.code;
    }
    if (currentOffset == totalPayloadLen) {
      e.reservedMode = null;
      return SerialWasmStep.done;
    }
    final remaining = totalPayloadLen - currentOffset;
    if (mode == WriteMode.singlePacket) {
      if (remaining > e.maxPacketSize) {
        return ErrorCode.packetTooBig.code;
      }
      if (!e.writeReady) {
        return SerialWasmStep.waitBackpressure;
      }
      _writeU32(outStartPtr, currentOffset);
      _writeU32(outEndPtr, totalPayloadLen);
      return SerialWasmStep.sendSlice;
    }
    if (mode == WriteMode.customFlow && e.custom == null) {
      return ErrorCode.unsupported.code;
    }
    if (!e.writeReady) {
      return SerialWasmStep.waitBackpressure;
    }
    int? peerMtu;
    if (mode == WriteMode.ivtFf03) {
      if (e.ivt.credits == 0) {
        return SerialWasmStep.waitCredit;
      }
      peerMtu = e.ivt.mtu;
    } else if (mode == WriteMode.customFlow) {
      if (e.custom!.credits == 0) {
        return SerialWasmStep.waitCredit;
      }
      peerMtu = e.custom!.mtu;
    }
    var limit = e.maxPacketSize;
    if (e.overrideChunkSize != null && e.overrideChunkSize! < limit) {
      limit = e.overrideChunkSize!;
    }
    if (peerMtu != null && peerMtu < limit) {
      limit = peerMtu;
    }
    if (limit <= 0) {
      return ErrorCode.invalidArg.code;
    }
    if (mode == WriteMode.ivtFf03) {
      e.ivt.credits -= 1;
      e.reservedMode = WriteMode.ivtFf03.code;
      e.reservedGeneration = 0;
    } else if (mode == WriteMode.customFlow) {
      e.custom!.credits -= 1;
      e.reservedMode = WriteMode.customFlow.code;
      e.reservedGeneration = e.customGeneration;
    } else {
      e.reservedMode = null;
    }
    final sliceLen = remaining < limit ? remaining : limit;
    _writeU32(outStartPtr, currentOffset);
    _writeU32(outEndPtr, currentOffset + sliceLen);
    return SerialWasmStep.sendSlice;
  }

  @override
  void allblueWasmConsumeWriteSlice(int engine) {
    _engines[engine]?.reservedMode = null;
  }

  @override
  int allblueWasmRefundWriteCredit(int engine) {
    final e = _engines[engine];
    if (e == null || e.state >= ConnectionState.disconnecting.code) {
      return 0;
    }
    final mode = e.reservedMode;
    e.reservedMode = null;
    if (mode == WriteMode.ivtFf03.code) {
      e.ivt.credits += 1;
      return 1;
    }
    if (mode == WriteMode.customFlow.code &&
        e.custom != null &&
        e.customGeneration == e.reservedGeneration) {
      e.custom!.credits += 1;
      return 1;
    }
    return 0;
  }

  @override
  int allblueWasmTryRead(int engine, int outPtr, int outCap) {
    final e = _engines[engine];
    if (e == null || outCap <= 0) {
      return 0;
    }
    final tmp = Uint8List(outCap);
    final n = e.trackB.tryRead(tmp);
    if (n > 0) {
      writeMemory(outPtr, Uint8List.sublistView(tmp, 0, n));
    }
    return n;
  }

  @override
  void allblueWasmClearReadBuffer(int engine) =>
      _engines[engine]?.trackB.clear();

  @override
  int allblueWasmBufferedLen(int engine) =>
      _engines[engine]?.trackB.length ?? 0;

  @override
  int allblueWasmDroppedInboundBytes(int engine) =>
      _engines[engine]?.trackB.dropped ?? 0;

  @override
  int allblueWasmOpenWatcher(int engine, int capacity) {
    final e = _engines[engine];
    if (e == null || e.state >= ConnectionState.disconnecting.code) {
      return 0;
    }
    final id = e.nextWatcherId++;
    e.watchers[id] = _SerialRing(capacity);
    return id;
  }

  @override
  int allblueWasmWatcherTryRead(
    int engine,
    int watcherId,
    int outPtr,
    int outCap,
  ) {
    final ring = _engines[engine]?.watchers[watcherId];
    if (ring == null || outCap <= 0) {
      return 0;
    }
    final tmp = Uint8List(outCap);
    final n = ring.tryRead(tmp);
    if (n > 0) {
      writeMemory(outPtr, Uint8List.sublistView(tmp, 0, n));
    }
    return n;
  }

  @override
  int allblueWasmWatcherBufferedLen(int engine, int watcherId) =>
      _engines[engine]?.watchers[watcherId]?.length ?? 0;

  @override
  void allblueWasmCloseWatcher(int engine, int watcherId) {
    _engines[engine]?.watchers.remove(watcherId);
  }
}
