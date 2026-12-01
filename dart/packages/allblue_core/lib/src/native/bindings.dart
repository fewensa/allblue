import 'dart:ffi';

import 'package:ffi/ffi.dart';

import 'structs.dart';

export 'structs.dart';

/// Complete `dart:ffi` symbol table covering all 36 functions in `allblue.h`.
final class AllblueBindings {
  AllblueBindings(DynamicLibrary lib)
      : abiVersion = lib.lookupFunction<Uint32 Function(), int Function()>(
          'allblue_abi_version',
        ),
        versionString = lib
            .lookupFunction<Pointer<Utf8> Function(), Pointer<Utf8> Function()>(
          'allblue_version_string',
        ),
        lastErrorMessage = lib
            .lookupFunction<Pointer<Utf8> Function(), Pointer<Utf8> Function()>(
          'allblue_last_error_message',
        ),
        channelSetCustomFlow = lib.lookupFunction<
            Int32 Function(Pointer<AllblueChannel>, Pointer<AllblueCustomFlow>),
            int Function(Pointer<AllblueChannel>,
                Pointer<AllblueCustomFlow>)>('allblue_channel_set_custom_flow'),
        channelWrite = lib.lookupFunction<
            Int32 Function(
              Pointer<AllblueChannel>,
              Pointer<Uint8>,
              Size,
              Int32,
            ),
            int Function(Pointer<AllblueChannel>, Pointer<Uint8>, int,
                int)>('allblue_channel_write'),
        channelRead = lib.lookupFunction<
            Int32 Function(
              Pointer<AllblueChannel>,
              Pointer<Uint8>,
              Size,
              Uint32,
              Pointer<Size>,
            ),
            int Function(
              Pointer<AllblueChannel>,
              Pointer<Uint8>,
              int,
              int,
              Pointer<Size>,
            )>('allblue_channel_read'),
        channelReadExact = lib.lookupFunction<
            Int32 Function(
              Pointer<AllblueChannel>,
              Pointer<Uint8>,
              Size,
              Uint32,
            ),
            int Function(Pointer<AllblueChannel>, Pointer<Uint8>, int,
                int)>('allblue_channel_read_exact'),
        channelTryRead = lib.lookupFunction<
            Int32 Function(
              Pointer<AllblueChannel>,
              Pointer<Uint8>,
              Size,
              Pointer<Size>,
            ),
            int Function(
              Pointer<AllblueChannel>,
              Pointer<Uint8>,
              int,
              Pointer<Size>,
            )>('allblue_channel_try_read'),
        channelClearReadBuffer = lib.lookupFunction<
            Int32 Function(Pointer<AllblueChannel>),
            int Function(
                Pointer<AllblueChannel>)>('allblue_channel_clear_read_buffer'),
        channelState = lib.lookupFunction<
            Int32 Function(Pointer<AllblueChannel>),
            int Function(Pointer<AllblueChannel>)>('allblue_channel_state'),
        channelMaxPacketSize = lib.lookupFunction<
            Size Function(Pointer<AllblueChannel>),
            int Function(
                Pointer<AllblueChannel>)>('allblue_channel_max_packet_size'),
        channelClose = lib.lookupFunction<
            Int32 Function(Pointer<AllblueChannel>),
            int Function(Pointer<AllblueChannel>)>('allblue_channel_close'),
        channelFree = lib.lookupFunction<Void Function(Pointer<AllblueChannel>),
            void Function(Pointer<AllblueChannel>)>('allblue_channel_free'),
        channelFreeNative = lib.lookup<NativeFinalizerFunction>(
          'allblue_channel_free',
        ),
        openCustom = lib.lookupFunction<
            Int32 Function(
              Pointer<AllblueCustomDriverVtable>,
              Size,
              Int32,
              Pointer<Pointer<AllblueChannel>>,
            ),
            int Function(
              Pointer<AllblueCustomDriverVtable>,
              int,
              int,
              Pointer<Pointer<AllblueChannel>>,
            )>('allblue_open_custom'),
        customSinkPushData = lib.lookupFunction<
            Void Function(Pointer<AllblueCustomSink>, Pointer<Uint8>, Size),
            void Function(Pointer<AllblueCustomSink>, Pointer<Uint8>,
                int)>('allblue_custom_sink_push_data'),
        customSinkPushFlowControl = lib.lookupFunction<
            Void Function(Pointer<AllblueCustomSink>, Pointer<Uint8>, Size),
            void Function(Pointer<AllblueCustomSink>, Pointer<Uint8>,
                int)>('allblue_custom_sink_push_flow_control'),
        customSinkNotifyWriteReady = lib.lookupFunction<
                Void Function(Pointer<AllblueCustomSink>),
                void Function(Pointer<AllblueCustomSink>)>(
            'allblue_custom_sink_notify_write_ready'),
        customSinkNotifyState = lib.lookupFunction<
            Void Function(Pointer<AllblueCustomSink>, Int32),
            void Function(Pointer<AllblueCustomSink>,
                int)>('allblue_custom_sink_notify_state'),
        customSinkFree = lib.lookupFunction<
            Void Function(Pointer<AllblueCustomSink>),
            void Function(
                Pointer<AllblueCustomSink>)>('allblue_custom_sink_free'),
        devicesFree = lib.lookupFunction<
            Void Function(Pointer<AllblueDeviceNative>, Size),
            void Function(
                Pointer<AllblueDeviceNative>, int)>('allblue_devices_free'),
        devices = lib.lookupFunction<
            Int32 Function(
              Int32,
              Pointer<NativeFunction<AllblueDeviceFilterNative>>,
              Pointer<Void>,
              Pointer<Pointer<AllblueDeviceNative>>,
              Pointer<Size>,
            ),
            int Function(
              int,
              Pointer<NativeFunction<AllblueDeviceFilterNative>>,
              Pointer<Void>,
              Pointer<Pointer<AllblueDeviceNative>>,
              Pointer<Size>,
            )>('allblue_devices'),
        discover = lib.lookupFunction<
            Int32 Function(
              Int32,
              Pointer<NativeFunction<AllblueDeviceFilterNative>>,
              Pointer<NativeFunction<AllblueDiscoverNative>>,
              Pointer<Void>,
              Pointer<Pointer<AllblueDiscoverer>>,
            ),
            int Function(
              int,
              Pointer<NativeFunction<AllblueDeviceFilterNative>>,
              Pointer<NativeFunction<AllblueDiscoverNative>>,
              Pointer<Void>,
              Pointer<Pointer<AllblueDiscoverer>>,
            )>('allblue_discover'),
        discoverStop = lib.lookupFunction<
            Void Function(Pointer<AllblueDiscoverer>),
            void Function(Pointer<AllblueDiscoverer>)>('allblue_discover_stop'),
        discoverWatcherOpen = lib.lookupFunction<
            Int32 Function(
              Int32,
              Size,
              Pointer<NativeFunction<AllblueDoorbellNative>>,
              Pointer<Void>,
              Pointer<Pointer<AllblueDiscoverWatcher>>,
            ),
            int Function(
              int,
              int,
              Pointer<NativeFunction<AllblueDoorbellNative>>,
              Pointer<Void>,
              Pointer<Pointer<AllblueDiscoverWatcher>>,
            )>('allblue_discover_watcher_open'),
        discoverWatcherTryNext = lib.lookupFunction<
            Int32 Function(
              Pointer<AllblueDiscoverWatcher>,
              Pointer<Pointer<AllblueDeviceNative>>,
            ),
            int Function(
              Pointer<AllblueDiscoverWatcher>,
              Pointer<Pointer<AllblueDeviceNative>>,
            )>('allblue_discover_watcher_try_next'),
        discoverWatcherClose = lib.lookupFunction<
                Void Function(Pointer<AllblueDiscoverWatcher>),
                void Function(Pointer<AllblueDiscoverWatcher>)>(
            'allblue_discover_watcher_close'),
        openBle = lib.lookupFunction<
            Int32 Function(
              Pointer<AllblueBleOpenOpts>,
              Pointer<Pointer<AllblueChannel>>,
            ),
            int Function(
              Pointer<AllblueBleOpenOpts>,
              Pointer<Pointer<AllblueChannel>>,
            )>('allblue_open_ble'),
        openClassic = lib.lookupFunction<
            Int32 Function(
              Pointer<AllblueClassicOpenOpts>,
              Pointer<Pointer<AllblueChannel>>,
            ),
            int Function(
              Pointer<AllblueClassicOpenOpts>,
              Pointer<Pointer<AllblueChannel>>,
            )>('allblue_open_classic'),
        openUsb = lib.lookupFunction<
            Int32 Function(
              Pointer<AllblueUsbOpenOpts>,
              Pointer<Pointer<AllblueChannel>>,
            ),
            int Function(
              Pointer<AllblueUsbOpenOpts>,
              Pointer<Pointer<AllblueChannel>>,
            )>('allblue_open_usb'),
        openSerial = lib.lookupFunction<
            Int32 Function(
              Pointer<AllblueSerialOpenOpts>,
              Pointer<Pointer<AllblueChannel>>,
            ),
            int Function(
              Pointer<AllblueSerialOpenOpts>,
              Pointer<Pointer<AllblueChannel>>,
            )>('allblue_open_serial'),
        channelWatch = lib.lookupFunction<
            Int32 Function(
              Pointer<AllblueChannel>,
              Pointer<NativeFunction<AllblueWatchDataNative>>,
              Pointer<Void>,
              Pointer<Uint64>,
            ),
            int Function(
              Pointer<AllblueChannel>,
              Pointer<NativeFunction<AllblueWatchDataNative>>,
              Pointer<Void>,
              Pointer<Uint64>,
            )>('allblue_channel_watch'),
        channelWatchState = lib.lookupFunction<
            Int32 Function(
              Pointer<AllblueChannel>,
              Pointer<NativeFunction<AllblueWatchStateNative>>,
              Pointer<Void>,
              Pointer<Uint64>,
            ),
            int Function(
              Pointer<AllblueChannel>,
              Pointer<NativeFunction<AllblueWatchStateNative>>,
              Pointer<Void>,
              Pointer<Uint64>,
            )>('allblue_channel_watch_state'),
        channelUnwatch = lib.lookupFunction<
            Int32 Function(Pointer<AllblueChannel>, Uint64),
            int Function(
                Pointer<AllblueChannel>, int)>('allblue_channel_unwatch'),
        watcherOpen = lib.lookupFunction<
            Int32 Function(
              Pointer<AllblueChannel>,
              Size,
              Pointer<NativeFunction<AllblueDoorbellNative>>,
              Pointer<Void>,
              Pointer<Pointer<AllblueWatcher>>,
            ),
            int Function(
              Pointer<AllblueChannel>,
              int,
              Pointer<NativeFunction<AllblueDoorbellNative>>,
              Pointer<Void>,
              Pointer<Pointer<AllblueWatcher>>,
            )>('allblue_watcher_open'),
        watcherTryRead = lib.lookupFunction<
            Int32 Function(
              Pointer<AllblueWatcher>,
              Pointer<Uint8>,
              Size,
              Pointer<Size>,
            ),
            int Function(
              Pointer<AllblueWatcher>,
              Pointer<Uint8>,
              int,
              Pointer<Size>,
            )>('allblue_watcher_try_read'),
        watcherClose = lib.lookupFunction<
            Void Function(Pointer<AllblueWatcher>),
            void Function(Pointer<AllblueWatcher>)>('allblue_watcher_close');

  final int Function() abiVersion;
  final Pointer<Utf8> Function() versionString;
  final Pointer<Utf8> Function() lastErrorMessage;
  final int Function(Pointer<AllblueChannel>, Pointer<AllblueCustomFlow>)
      channelSetCustomFlow;
  final int Function(Pointer<AllblueChannel>, Pointer<Uint8>, int, int)
      channelWrite;
  final int Function(
    Pointer<AllblueChannel>,
    Pointer<Uint8>,
    int,
    int,
    Pointer<Size>,
  ) channelRead;
  final int Function(Pointer<AllblueChannel>, Pointer<Uint8>, int, int)
      channelReadExact;
  final int Function(
    Pointer<AllblueChannel>,
    Pointer<Uint8>,
    int,
    Pointer<Size>,
  ) channelTryRead;
  final int Function(Pointer<AllblueChannel>) channelClearReadBuffer;
  final int Function(Pointer<AllblueChannel>) channelState;
  final int Function(Pointer<AllblueChannel>) channelMaxPacketSize;
  final int Function(Pointer<AllblueChannel>) channelClose;
  final void Function(Pointer<AllblueChannel>) channelFree;
  final Pointer<NativeFinalizerFunction> channelFreeNative;
  final int Function(
    Pointer<AllblueCustomDriverVtable>,
    int,
    int,
    Pointer<Pointer<AllblueChannel>>,
  ) openCustom;
  final void Function(Pointer<AllblueCustomSink>, Pointer<Uint8>, int)
      customSinkPushData;
  final void Function(Pointer<AllblueCustomSink>, Pointer<Uint8>, int)
      customSinkPushFlowControl;
  final void Function(Pointer<AllblueCustomSink>) customSinkNotifyWriteReady;
  final void Function(Pointer<AllblueCustomSink>, int) customSinkNotifyState;
  final void Function(Pointer<AllblueCustomSink>) customSinkFree;
  final void Function(Pointer<AllblueDeviceNative>, int) devicesFree;
  final int Function(
    int,
    Pointer<NativeFunction<AllblueDeviceFilterNative>>,
    Pointer<Void>,
    Pointer<Pointer<AllblueDeviceNative>>,
    Pointer<Size>,
  ) devices;
  final int Function(
    int,
    Pointer<NativeFunction<AllblueDeviceFilterNative>>,
    Pointer<NativeFunction<AllblueDiscoverNative>>,
    Pointer<Void>,
    Pointer<Pointer<AllblueDiscoverer>>,
  ) discover;
  final void Function(Pointer<AllblueDiscoverer>) discoverStop;
  final int Function(
    int,
    int,
    Pointer<NativeFunction<AllblueDoorbellNative>>,
    Pointer<Void>,
    Pointer<Pointer<AllblueDiscoverWatcher>>,
  ) discoverWatcherOpen;
  final int Function(
    Pointer<AllblueDiscoverWatcher>,
    Pointer<Pointer<AllblueDeviceNative>>,
  ) discoverWatcherTryNext;
  final void Function(Pointer<AllblueDiscoverWatcher>) discoverWatcherClose;
  final int Function(
    Pointer<AllblueBleOpenOpts>,
    Pointer<Pointer<AllblueChannel>>,
  ) openBle;
  final int Function(
    Pointer<AllblueClassicOpenOpts>,
    Pointer<Pointer<AllblueChannel>>,
  ) openClassic;
  final int Function(
    Pointer<AllblueUsbOpenOpts>,
    Pointer<Pointer<AllblueChannel>>,
  ) openUsb;
  final int Function(
    Pointer<AllblueSerialOpenOpts>,
    Pointer<Pointer<AllblueChannel>>,
  ) openSerial;
  final int Function(
    Pointer<AllblueChannel>,
    Pointer<NativeFunction<AllblueWatchDataNative>>,
    Pointer<Void>,
    Pointer<Uint64>,
  ) channelWatch;
  final int Function(
    Pointer<AllblueChannel>,
    Pointer<NativeFunction<AllblueWatchStateNative>>,
    Pointer<Void>,
    Pointer<Uint64>,
  ) channelWatchState;
  final int Function(Pointer<AllblueChannel>, int) channelUnwatch;
  final int Function(
    Pointer<AllblueChannel>,
    int,
    Pointer<NativeFunction<AllblueDoorbellNative>>,
    Pointer<Void>,
    Pointer<Pointer<AllblueWatcher>>,
  ) watcherOpen;
  final int Function(
    Pointer<AllblueWatcher>,
    Pointer<Uint8>,
    int,
    Pointer<Size>,
  ) watcherTryRead;
  final void Function(Pointer<AllblueWatcher>) watcherClose;
}
