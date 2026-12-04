import 'dart:async';
import 'dart:ffi';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';
import '../exception.dart';
import '../write_report.dart';
import 'bindings.dart';
import 'library_loader.dart';

final class _Report extends Struct {
  @Uint32()
  external int size;
  @Int32()
  external int outcome;
  @Int32()
  external int confirmation;
  @Int32()
  external int status;
  @Size()
  external int confirmed;
  @Size()
  external int unknown;
  @Size()
  external int unsent;
  @Uint8()
  external int observes;
}

typedef _Submitted = Void Function(Pointer<Void>);
@Native<_Submitted>(
    symbol: 'allblue_dart_post_submitted',
    assetId: 'package:allblue_core/packet_port')
external void _postSubmitted(Pointer<Void> ctx);

final class _SubmissionPort extends Struct {
  @Int64()
  external int port;
  external Pointer<NativeFunction<Int8 Function(Int64, Pointer<Dart_CObject>)>>
      post;
  @Uint8()
  external int fired;
}

Future<WriteReport> reportNativeWrite(
    Pointer<AllblueChannel> channel,
    Uint8List data,
    int mode,
    void Function()? callback,
    Future<Object?> Function(List<Object>) dispatch,
    {List<Object?>? target}) async {
  final lib = AllblueNativeLibrary.instance;
  final prepare = lib.library.lookupFunction<
      Int32 Function(Pointer<AllblueChannel>, Pointer<Pointer<Void>>),
      int Function(Pointer<AllblueChannel>,
          Pointer<Pointer<Void>>)>('allblue_channel_prepare_write');
  final ticket = using((arena) {
    final out = arena<Pointer<Void>>();
    lib.checkStatus(prepare(channel, out));
    return out.value;
  });
  final port = callback == null ? null : ReceivePort();
  final arrived = Completer<void>();
  port?.listen((_) {
    if (arrived.isCompleted) return;
    try {
      Zone.current.runGuarded(callback!);
    } finally {
      arrived.complete();
    }
  });
  try {
    final result = await dispatch([
      'report',
      ticket.address,
      TransferableTypedData.fromList([data]),
      mode,
      port?.sendPort.nativePort ?? 0,
      if (target != null) target,
    ]) as List<Object?>;
    final report = result[0] as WriteReport;
    if (result[1] == true) await arrived.future;
    return report;
  } finally {
    port?.close();
    lib.library.lookupFunction<Void Function(Pointer<Void>),
        void Function(Pointer<Void>)>('allblue_prepared_write_free')(ticket);
  }
}

List<Object?> executePreparedWrite(List<Object> cmd) {
  final lib = AllblueNativeLibrary.instance;
  final bytes = (cmd[2] as TransferableTypedData).materialize().asUint8List();
  final port = cmd[4] as int;
  return using((arena) {
    final out = arena<_Report>();
    out.ref.size = sizeOf<_Report>();
    final buf = arena<Uint8>(bytes.isEmpty ? 1 : bytes.length);
    buf.asTypedList(bytes.length).setAll(0, bytes);
    final ctx = arena<_SubmissionPort>();
    ctx.ref
      ..port = port
      ..post = NativeApi.postCObject;
    final ticket = Pointer<Void>.fromAddress(cmd[1] as int);
    final mode = cmd[3] as int;
    final callback = port == 0
        ? nullptr.cast<NativeFunction<_Submitted>>()
        : Native.addressOf<NativeFunction<_Submitted>>(_postSubmitted);
    final int status;
    if (cmd.length == 6) {
      final target = cmd[5] as List<Object?>;
      final uuid = target[0] as String?;
      final run = lib.library.lookupFunction<
          Int32 Function(
              Pointer<Void>,
              Pointer<Utf8>,
              Int32,
              Int32,
              Pointer<Uint8>,
              Size,
              Pointer<NativeFunction<_Submitted>>,
              Pointer<Void>,
              Pointer<_Report>),
          int Function(
              Pointer<Void>,
              Pointer<Utf8>,
              int,
              int,
              Pointer<Uint8>,
              int,
              Pointer<NativeFunction<_Submitted>>,
              Pointer<Void>,
              Pointer<_Report>)>('allblue_ble_prepared_write_report');
      status = run(ticket, uuid?.toNativeUtf8(allocator: arena) ?? nullptr,
          target[1] as int, mode, buf, bytes.length, callback, ctx.cast(), out);
    } else {
      final run = lib.library.lookupFunction<
          Int32 Function(
              Pointer<Void>,
              Pointer<Uint8>,
              Size,
              Int32,
              Pointer<NativeFunction<_Submitted>>,
              Pointer<Void>,
              Pointer<_Report>),
          int Function(
              Pointer<Void>,
              Pointer<Uint8>,
              int,
              int,
              Pointer<NativeFunction<_Submitted>>,
              Pointer<Void>,
              Pointer<_Report>)>('allblue_prepared_write_report');
      status = run(ticket, buf, bytes.length, mode, callback, ctx.cast(), out);
    }
    final r = out.ref;
    final error = status != 0 ? status : r.status;
    final unknown = r.unknown;
    return [
      WriteReport(
          outcome: status != 0
              ? WriteOutcome.failure
              : WriteOutcome.values[r.outcome],
          confirmation: WriteConfirmation.values[r.confirmation],
          confirmedBytes: r.confirmed,
          submittedUnknownBytes:
              unknown == -1 || sizeOf<Size>() == 4 && unknown == 0xffffffff
                  ? null
                  : unknown,
          unsubmittedBytes: status != 0 ? bytes.length : r.unsent,
          observesSubmission: r.observes != 0,
          error: error == 0
              ? null
              : ALLBlueException.fromStatus(error, lib.lastErrorMessage())),
      ctx.ref.fired != 0
    ];
  });
}

void cancelNativeWrites(Pointer<AllblueChannel> ch) {
  final lib = AllblueNativeLibrary.instance;
  lib.checkStatus(lib.library.lookupFunction<
      Int32 Function(Pointer<AllblueChannel>),
      int Function(
          Pointer<AllblueChannel>)>('allblue_channel_cancel_writes')(ch));
}
