import 'dart:ffi';

import 'package:ffi/ffi.dart';

import '../access.dart';
import '../exception.dart';
import 'library_loader.dart';

final class _Dialog extends Opaque {}

final class _Prompt extends Struct {
  @Uint64()
  external int ticket;
  @Int32()
  external int kind;
  @Int32()
  external int passkey;
  external Pointer<Utf8> deviceId;
  external Pointer<Utf8> displayPin;
}

typedef _Pending = ({int ticket, PairingChallenge challenge});

final class _NativeDialog {
  _NativeDialog(this.lib, this.handle);

  final AllblueNativeLibrary lib;
  final Pointer<_Dialog> handle;

  static _NativeDialog create(Duration timeout) {
    final milliseconds = (timeout.inMicroseconds + 999) ~/ 1000;
    if (milliseconds <= 0 || milliseconds > 0xffffffff) {
      throw const ALLBlueInvalidArgException('Invalid Classic pairing timeout');
    }
    final lib = AllblueNativeLibrary.instance;
    const requiredSymbols = [
      'allblue_pairing_dialog_new',
      'allblue_pairing_dialog_take',
      'allblue_pairing_dialog_reply',
      'allblue_pairing_dialog_cancel',
      'allblue_pairing_dialog_free',
      'allblue_pairing_prompt_free',
      'allblue_request_access_with_pairing_dialog',
    ];
    if (!requiredSymbols.every(lib.library.providesSymbol)) {
      throw const ALLBlueUnsupportedException(
          'Native managed pairing is unavailable');
    }
    final create = lib.library.lookupFunction<
        Int32 Function(Uint32, Pointer<Pointer<_Dialog>>),
        int Function(int, Pointer<Pointer<_Dialog>>)>(requiredSymbols.first);
    return using((arena) {
      final out = arena<Pointer<_Dialog>>();
      lib.checkStatus(create(milliseconds, out));
      return _NativeDialog(lib, out.value);
    });
  }

  _Pending? take() {
    final take = lib.library.lookupFunction<
        Int32 Function(Pointer<_Dialog>, Pointer<Pointer<_Prompt>>),
        int Function(Pointer<_Dialog>, Pointer<Pointer<_Prompt>>)>(
      'allblue_pairing_dialog_take',
    );
    final freePrompt = lib.library.lookupFunction<
        Void Function(Pointer<_Prompt>),
        void Function(Pointer<_Prompt>)>('allblue_pairing_prompt_free');
    return using((arena) {
      final out = arena<Pointer<_Prompt>>();
      lib.checkStatus(take(handle, out));
      final prompt = out.value;
      if (prompt == nullptr) return null;
      try {
        final data = prompt.ref;
        final kind = switch (data.kind) {
          1 => PairingChallengeKind.requestPin,
          2 => PairingChallengeKind.confirm,
          3 => PairingChallengeKind.displayPin,
          _ =>
            throw const ALLBlueInvalidArgException('Unknown pairing challenge'),
        };
        return (
          ticket: data.ticket,
          challenge: PairingChallenge(kind, data.deviceId.toDartString(),
              passkey: data.passkey < 0 ? null : data.passkey,
              pin: data.displayPin == nullptr
                  ? null
                  : data.displayPin.toDartString()),
        );
      } finally {
        freePrompt(prompt);
      }
    });
  }

  void reply(int ticket, PairingReply reply) {
    final send = lib.library.lookupFunction<
        Int32 Function(Pointer<_Dialog>, Uint64, Int32, Pointer<Utf8>),
        int Function(Pointer<_Dialog>, int, int, Pointer<Utf8>)>(
      'allblue_pairing_dialog_reply',
    );
    final decision =
        reply.decision == PairingDecision.cancel ? -11 : reply.decision.index;
    final pin = reply.pin;
    if (pin?.contains('\u0000') ?? false) {
      throw const ALLBlueInvalidArgException(
          'Pairing PIN contains an embedded null');
    }
    using((arena) {
      lib.checkStatus(send(handle, ticket, decision,
          pin?.toNativeUtf8(allocator: arena) ?? nullptr));
    });
  }

  void cancel() => _lifecycle('allblue_pairing_dialog_cancel');
  void dispose() => _lifecycle('allblue_pairing_dialog_free');

  void _lifecycle(String symbol) {
    lib.library.lookupFunction<Void Function(Pointer<_Dialog>),
        void Function(Pointer<_Dialog>)>(symbol)(handle);
  }
}

Future<T> withNativePairingDialog<T>(
  Duration timeout,
  PairingHandler handler,
  Future<T> Function(int dialogAddress) request,
) async {
  final dialog = _NativeDialog.create(timeout);
  final work = Future<T>.sync(() => request(dialog.handle.address));
  var finished = false;

  Future<T> respond() async {
    while (!finished) {
      final _Pending? pending;
      try {
        pending = dialog.take();
      } on ALLBlueTimeoutException {
        return work;
      } on ALLBlueCancelledException {
        return work;
      }
      if (pending == null) {
        await Future<void>.delayed(const Duration(milliseconds: 25));
        continue;
      }
      final reply = await handler(pending.challenge);
      if (finished) break;
      try {
        dialog.reply(pending.ticket, reply);
      } on ALLBlueTimeoutException {
        return work;
      } on ALLBlueCancelledException {
        return work;
      } on ALLBlueNotFoundException {
        return work;
      }
    }
    return work;
  }

  try {
    return await Future.any([work, respond()]);
  } finally {
    finished = true;
    dialog.cancel();
    try {
      await work;
    } catch (_) {
      // The race above already observed any native failure.
    } finally {
      dialog.dispose();
    }
  }
}
