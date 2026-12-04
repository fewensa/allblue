@TestOn('linux')
library;

import 'dart:async';
import 'dart:ffi';
import 'dart:io';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';
import 'package:ffi/ffi.dart';
import 'package:test/test.dart';

const _tcsanow = 0;

final class _LinuxPty {
  _LinuxPty._(this.masterFd, this.slaveFd, this.slavePath, this._libc);

  final int masterFd;
  final int slaveFd;
  final String slavePath;
  final _PosixLibc _libc;
  bool _closed = false;

  static _LinuxPty open() {
    final libc = _PosixLibc();
    final masterPtr = calloc<Int32>();
    final slavePtr = calloc<Int32>();
    final nameBuf = calloc<Uint8>(256);
    final termios = calloc<Uint8>(256);
    try {
      final rc = libc.openpty(masterPtr, slavePtr, nameBuf, nullptr, nullptr);
      if (rc != 0) {
        throw StateError('openpty() failed with status $rc');
      }
      final masterFd = masterPtr.value;
      final slaveFd = slavePtr.value;
      // Put both ends into raw 8-bit clean binary mode.
      for (final fd in [masterFd, slaveFd]) {
        if (libc.tcgetattr(fd, termios) == 0) {
          libc.cfmakeraw(termios);
          libc.tcsetattr(fd, _tcsanow, termios);
        }
      }
      final path = nameBuf.cast<Utf8>().toDartString();
      return _LinuxPty._(masterFd, slaveFd, path, libc);
    } finally {
      calloc.free(masterPtr);
      calloc.free(slavePtr);
      calloc.free(nameBuf);
      calloc.free(termios);
    }
  }

  void writeMaster(Uint8List bytes) {
    final buf = calloc<Uint8>(bytes.length);
    try {
      buf.asTypedList(bytes.length).setAll(0, bytes);
      var offset = 0;
      while (offset < bytes.length) {
        final written = _libc.write(
          masterFd,
          buf + offset,
          bytes.length - offset,
        );
        if (written <= 0) {
          throw StateError('PTY master write failed: $written');
        }
        offset += written;
      }
    } finally {
      calloc.free(buf);
    }
  }

  Uint8List readMasterExact(int length) {
    final out = Uint8List(length);
    final buf = calloc<Uint8>(length);
    try {
      var offset = 0;
      while (offset < length) {
        final n = _libc.read(masterFd, buf + offset, length - offset);
        if (n <= 0) {
          throw StateError('PTY master read failed: $n');
        }
        offset += n;
      }
      out.setAll(0, buf.asTypedList(length));
      return out;
    } finally {
      calloc.free(buf);
    }
  }

  void close() {
    if (_closed) {
      return;
    }
    _closed = true;
    _libc.close(slaveFd);
    _libc.close(masterFd);
  }
}

final class _PosixLibc {
  _PosixLibc() {
    final proc = DynamicLibrary.process();
    final utilLib = proc.providesSymbol('openpty')
        ? proc
        : DynamicLibrary.open('libutil.so.1');
    openpty = utilLib.lookupFunction<
        Int32 Function(
          Pointer<Int32>,
          Pointer<Int32>,
          Pointer<Uint8>,
          Pointer<Void>,
          Pointer<Void>,
        ),
        int Function(
          Pointer<Int32>,
          Pointer<Int32>,
          Pointer<Uint8>,
          Pointer<Void>,
          Pointer<Void>,
        )>('openpty');
    tcgetattr = proc.lookupFunction<Int32 Function(Int32, Pointer<Uint8>),
        int Function(int, Pointer<Uint8>)>('tcgetattr');
    cfmakeraw = proc.lookupFunction<Void Function(Pointer<Uint8>),
        void Function(Pointer<Uint8>)>(
      'cfmakeraw',
    );
    tcsetattr = proc.lookupFunction<
        Int32 Function(Int32, Int32, Pointer<Uint8>),
        int Function(int, int, Pointer<Uint8>)>('tcsetattr');
    read = proc.lookupFunction<IntPtr Function(Int32, Pointer<Uint8>, Size),
        int Function(int, Pointer<Uint8>, int)>('read');
    write = proc.lookupFunction<IntPtr Function(Int32, Pointer<Uint8>, Size),
        int Function(int, Pointer<Uint8>, int)>('write');
    close =
        proc.lookupFunction<Int32 Function(Int32), int Function(int)>('close');
  }

  late final int Function(
    Pointer<Int32>,
    Pointer<Int32>,
    Pointer<Uint8>,
    Pointer<Void>,
    Pointer<Void>,
  ) openpty;
  late final int Function(int, Pointer<Uint8>) tcgetattr;
  late final void Function(Pointer<Uint8>) cfmakeraw;
  late final int Function(int, int, Pointer<Uint8>) tcsetattr;
  late final int Function(int, Pointer<Uint8>, int) read;
  late final int Function(int, Pointer<Uint8>, int) write;
  late final int Function(int) close;
}

void main() {
  test('real Linux openpty SerialEndpoint bidirectional round-trip + watch()',
      () async {
    if (!Platform.isLinux) {
      return;
    }

    final pty = _LinuxPty.open();
    addTearDown(pty.close);

    final channel = await ALLBlue.open(
      SerialEndpoint(
        path: pty.slavePath,
        baudRate: 115200,
        dataBits: 8,
        parity: SerialParity.none,
        stopBits: SerialStopBits.one,
        flowControl: SerialFlowControl.none,
      ),
    );
    try {
      expect(channel.state, ConnectionState.connected);
      expect(channel.maxPacketSize, greaterThan(0));

      // Attach Track A wire-tap before traffic flows.
      final watched = BytesBuilder(copy: false);
      final inboundPayload = Uint8List.fromList([
        0x1B,
        0x40,
        0x00,
        0xFF,
        0x55,
        0xAA,
        0x10,
        0x04,
        0x01,
        0x7F,
      ]);
      final watchDone = Completer<void>();
      final watchSub = channel.watch().listen((chunk) {
        watched.add(chunk);
        if (watched.length >= inboundPayload.length && !watchDone.isCompleted) {
          watchDone.complete();
        }
      });

      // Outbound: Dart channel.write -> Linux kernel PTY -> master fd read.
      final outbound = Uint8List.fromList([0xDE, 0xAD, 0xBE, 0xEF, 0x01, 0x02]);
      var submitted = false;
      final report = await channel.writeReport(outbound,
          onSubmitted: () => submitted = true);
      expect(submitted, isTrue);
      expect([
        report.outcome,
        report.confirmation,
        report.confirmedBytes
      ], [
        WriteOutcome.success,
        WriteConfirmation.osAccepted,
        outbound.length
      ]);
      final receivedOnMaster = pty.readMasterExact(outbound.length);
      expect(receivedOnMaster, outbound);

      // Inbound: master fd write -> Rust UnixTermiosBackend -> Track A + Track B.
      final readFuture = channel.readExact(
        inboundPayload.length,
        timeout: const Duration(seconds: 3),
      );
      pty.writeMaster(inboundPayload);

      final receivedOnChannel = await readFuture;
      await watchDone.future.timeout(const Duration(seconds: 3));

      expect(receivedOnChannel, inboundPayload);
      expect(watched.toBytes(), inboundPayload);

      await watchSub.cancel();
    } finally {
      await channel.close();
    }
    expect(channel.state, ConnectionState.disconnected);
  });
}
