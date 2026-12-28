import 'dart:async';
import 'dart:ffi';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';
import '../hid_exception.dart';
import '../hid_write_report.dart';
import 'hid_bindings.dart';
import 'hid_library_loader.dart';
import 'native_port.dart';

typedef _Submitted = Void Function(Pointer<Void>);

final class _Output extends Struct {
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

Future<HidWriteReport> reportOutput(
    Pointer<AllblueHidDevice> device,
    int id,
    Uint8List payload,
    void Function()? onSubmitted,
    Future<Object?> Function(List<Object>) dispatch) async {
  final lib = AllblueHidNativeLibrary.instance;
  if (!lib.library.providesSymbol('allblue_hid_prepare_output_write')) {
    throw const ALLBlueHidUnsupportedException(
        'The loaded HID library does not support prepared output');
  }
  final ticket = using((arena) {
    final out = arena<Pointer<Void>>();
    final prepare = lib.library.lookupFunction<
        Int32 Function(Pointer<AllblueHidDevice>, Pointer<Pointer<Void>>),
        int Function(Pointer<AllblueHidDevice>,
            Pointer<Pointer<Void>>)>('allblue_hid_prepare_output_write');
    lib.checkStatus(prepare(device, out));
    return out.value;
  });
  final drained = Completer<void>();
  final port = onSubmitted == null ? null : ReceivePort();
  port?.listen((dynamic marker) {
    if (marker == -1) return;
    if (marker == 1) {
      Zone.current.runGuarded(onSubmitted!);
    } else {
      drained.complete();
    }
  });
  try {
    final command = <Object>[
      'report',
      ticket.address,
      id,
      TransferableTypedData.fromList([payload]),
      port?.sendPort ?? 0
    ];
    // Reserve the ticket and snapshot the payload at entry. Dispatch to the
    // worker after the caller has received its pending operation.
    final raw =
        await Future.microtask(() => dispatch(command)) as List<Object?>;
    return raw.single! as HidWriteReport;
  } finally {
    if (port != null) {
      port.sendPort.send(null);
      await drained.future;
      port.close();
    }
    lib.library.lookupFunction<
        Void Function(Pointer<Void>),
        void Function(
            Pointer<Void>)>('allblue_hid_prepared_write_free')(ticket);
  }
}

List<Object?> executeOutput(List<Object> cmd) {
  final lib = AllblueHidNativeLibrary.instance;
  final bytes = (cmd[3] as TransferableTypedData).materialize().asUint8List();
  return using((arena) {
    final buf = arena<Uint8>(bytes.isEmpty ? 1 : bytes.length);
    buf.asTypedList(bytes.length).setAll(0, bytes);
    final out = arena<_Output>();
    out.ref.size = sizeOf<_Output>();
    final report = lib.library.lookupFunction<
        Int32 Function(
            Pointer<Void>,
            Uint8,
            Pointer<Uint8>,
            Size,
            Pointer<NativeFunction<_Submitted>>,
            Pointer<Void>,
            Pointer<_Output>),
        int Function(
            Pointer<Void>,
            int,
            Pointer<Uint8>,
            int,
            Pointer<NativeFunction<_Submitted>>,
            Pointer<Void>,
            Pointer<_Output>)>('allblue_hid_prepared_output_write_report');
    final destination = cmd[4];
    final target =
        destination is SendPort ? NativePort(lib.library, destination) : null;
    final int status;
    try {
      status = report(
          Pointer.fromAddress(cmd[1] as int),
          cmd[2] as int,
          buf,
          bytes.length,
          target?.bell ?? nullptr,
          target?.context ?? nullptr,
          out);
    } finally {
      target?.close();
    }
    final r = out.ref;
    final code = status == 0 ? r.status : status;
    final unknown = r.unknown;
    return [
      HidWriteReport(
          outcome: status == 0
              ? HidWriteOutcome.values[r.outcome]
              : HidWriteOutcome.failure,
          confirmation: HidWriteConfirmation.values[r.confirmation],
          confirmedBytes: r.confirmed,
          submittedUnknownBytes:
              unknown == -1 || sizeOf<Size>() == 4 && unknown == 0xffffffff
                  ? null
                  : unknown,
          unsubmittedBytes: status == 0 ? r.unsent : bytes.length,
          observesSubmission: r.observes != 0,
          error: code == 0
              ? null
              : ALLBlueHidException.fromStatus(code, lib.lastErrorMessage()))
    ];
  });
}

void cancelOutput(Pointer<AllblueHidDevice> device) {
  final lib = AllblueHidNativeLibrary.instance;
  if (!lib.library.providesSymbol('allblue_hid_cancel_writes')) {
    throw const ALLBlueHidUnsupportedException(
        'HID output cancellation unavailable');
  }
  lib.checkStatus(lib.library.lookupFunction<
      Int32 Function(Pointer<AllblueHidDevice>),
      int Function(
          Pointer<AllblueHidDevice>)>('allblue_hid_cancel_writes')(device));
}
