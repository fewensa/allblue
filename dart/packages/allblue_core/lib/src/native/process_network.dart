import 'dart:ffi';
import 'dart:isolate';

import 'package:ffi/ffi.dart';

import '../exception.dart';
import '../net.dart';
import 'library_loader.dart';
import 'net_open.dart';
import 'net_structs.dart';

/// Lease for the process default used by new unbound sockets and DNS.
final class ProcessNetworkBinding implements Finalizable {
  ProcessNetworkBinding._(this._address) {
    _finalizer.attach(this, Pointer<Void>.fromAddress(_address), detach: this);
  }

  static const _acquireSymbol = 'allblue_process_network_acquire';
  static const _wifiSymbol = 'allblue_process_network_acquire_wifi';
  static const _releaseSymbol = 'allblue_process_network_release';
  static const _freeSymbol = 'allblue_process_network_free';

  static final _finalizer = NativeFinalizer(
    AllblueNativeLibrary.instance.library.lookup<NativeFinalizerFunction>(
      _freeSymbol,
    ),
  );
  int _address;
  Future<void>? _closing;

  /// Acquires a route from a Wi-Fi configuration or a selected OS network.
  static Future<ProcessNetworkBinding> acquire({
    WifiHotspotConfig? wifi,
    NetworkBinding? binding,
    bool interactive = false,
  }) async {
    if ((wifi == null) == (binding == null)) {
      throw const ALLBlueInvalidArgException(
        'Select exactly one Wi-Fi configuration or network binding',
      );
    }
    final address = await Isolate.run(() => using((arena) {
          final lib = AllblueNativeLibrary.instance;
          final library = lib.library;
          final symbol = wifi == null ? _acquireSymbol : _wifiSymbol;
          if (!library.providesSymbol(symbol) ||
              !library.providesSymbol(_releaseSymbol) ||
              !library.providesSymbol(_freeSymbol)) {
            throw const ALLBlueUnsupportedException(
              'Process network binding is unavailable',
            );
          }
          final out = arena<Pointer<Void>>();
          if (wifi == null) {
            final acquire = library.lookupFunction<
                Int32 Function(Pointer<NativeBinding>, Pointer<Pointer<Void>>),
                int Function(
                    Pointer<NativeBinding>, Pointer<Pointer<Void>>)>(symbol);
            lib.checkStatus(acquire(nativeBinding(arena, binding), out));
          } else {
            final acquire = library.lookupFunction<
                Int32 Function(
                    Pointer<NativeWifiConfig>, Uint8, Pointer<Pointer<Void>>),
                int Function(Pointer<NativeWifiConfig>, int,
                    Pointer<Pointer<Void>>)>(symbol);
            lib.checkStatus(
                acquire(nativeWifi(arena, wifi), interactive ? 1 : 0, out));
          }
          return out.value.address;
        }));
    return ProcessNetworkBinding._(address);
  }

  /// Releases the route. If restoring the default fails, close can be retried.
  Future<void> close() {
    if (_address == 0) return Future.value();
    return _closing ??= _release(_address).then((_) {
      _finalizer.detach(this);
      _address = 0;
    }).whenComplete(() {
      _closing = null;
    });
  }

  static Future<void> _release(int address) => Isolate.run(() {
        final lib = AllblueNativeLibrary.instance;
        final release = lib.library.lookupFunction<
            Int32 Function(Pointer<Void>),
            int Function(Pointer<Void>)>(_releaseSymbol);
        lib.checkStatus(release(Pointer<Void>.fromAddress(address)));
      });
}
