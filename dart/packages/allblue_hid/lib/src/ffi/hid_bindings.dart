import 'dart:ffi';

import 'package:ffi/ffi.dart';

import 'hid_structs.dart';

export 'hid_structs.dart';

typedef _LastErrorNative = Pointer<Utf8> Function();
typedef HidLastErrorDart = Pointer<Utf8> Function();

typedef _OpenCustomNative = Int32 Function(
  Pointer<AllblueHidCustomVtableNative> vtable,
  Pointer<Pointer<AllblueHidDevice>> outDev,
);
typedef HidOpenCustomDart = int Function(
  Pointer<AllblueHidCustomVtableNative> vtable,
  Pointer<Pointer<AllblueHidDevice>> outDev,
);

typedef _InputSinkPushNative = Int32 Function(
  Pointer<AllblueHidInputSink> sink,
  Uint8 reportId,
  Pointer<Uint8> payload,
  Size len,
);
typedef HidInputSinkPushDart = int Function(
  Pointer<AllblueHidInputSink> sink,
  int reportId,
  Pointer<Uint8> payload,
  int len,
);

typedef _InputSinkDisconnectNative = Int32 Function(
  Pointer<AllblueHidInputSink> sink,
);
typedef HidInputSinkDisconnectDart = int Function(
  Pointer<AllblueHidInputSink> sink,
);

typedef _InputSinkFreeNative = Void Function(Pointer<AllblueHidInputSink> sink);
typedef HidInputSinkFreeDart = void Function(Pointer<AllblueHidInputSink> sink);

typedef _OpenNative = Int32 Function(
  Pointer<Utf8> deviceIdOrPath,
  Pointer<Pointer<AllblueHidDevice>> outDev,
);
typedef HidOpenDart = int Function(
  Pointer<Utf8> deviceIdOrPath,
  Pointer<Pointer<AllblueHidDevice>> outDev,
);

typedef _OpenAndroidFdNative = Int32 Function(
  Int32 fd,
  Uint8 interfaceNumber,
  Pointer<Pointer<AllblueHidDevice>> outDev,
);
typedef HidOpenAndroidFdDart = int Function(
  int fd,
  int interfaceNumber,
  Pointer<Pointer<AllblueHidDevice>> outDev,
);

typedef _CloseNative = Int32 Function(Pointer<AllblueHidDevice> dev);
typedef HidCloseDart = int Function(Pointer<AllblueHidDevice> dev);

typedef _FreeNative = Void Function(Pointer<AllblueHidDevice> dev);
typedef HidFreeDart = void Function(Pointer<AllblueHidDevice> dev);

typedef _WriteOutputNative = Int32 Function(
  Pointer<AllblueHidDevice> dev,
  Uint8 reportId,
  Pointer<Uint8> payload,
  Size len,
  Pointer<Size> outWritten,
);
typedef HidWriteOutputDart = int Function(
  Pointer<AllblueHidDevice> dev,
  int reportId,
  Pointer<Uint8> payload,
  int len,
  Pointer<Size> outWritten,
);

typedef _ReadInputNative = Int32 Function(
  Pointer<AllblueHidDevice> dev,
  Pointer<Uint8> outReportId,
  Pointer<Uint8> buf,
  Size cap,
  Int64 timeoutMs,
  Pointer<Size> outLen,
);
typedef HidReadInputDart = int Function(
  Pointer<AllblueHidDevice> dev,
  Pointer<Uint8> outReportId,
  Pointer<Uint8> buf,
  int cap,
  int timeoutMs,
  Pointer<Size> outLen,
);

typedef _ClearReadBufferNative = Int32 Function(Pointer<AllblueHidDevice> dev);
typedef HidClearReadBufferDart = int Function(Pointer<AllblueHidDevice> dev);

typedef _SendFeatureNative = Int32 Function(
  Pointer<AllblueHidDevice> dev,
  Uint8 reportId,
  Pointer<Uint8> payload,
  Size len,
);
typedef HidSendFeatureDart = int Function(
  Pointer<AllblueHidDevice> dev,
  int reportId,
  Pointer<Uint8> payload,
  int len,
);

typedef _GetFeatureNative = Int32 Function(
  Pointer<AllblueHidDevice> dev,
  Uint8 reportId,
  Pointer<Uint8> buf,
  Size cap,
  Pointer<Size> outLen,
);
typedef HidGetFeatureDart = int Function(
  Pointer<AllblueHidDevice> dev,
  int reportId,
  Pointer<Uint8> buf,
  int cap,
  Pointer<Size> outLen,
);

typedef _DevicesNative = Int32 Function(
  Pointer<NativeFunction<AllblueHidFilterNative>> filter,
  Pointer<Void> userData,
  Pointer<Pointer<AllblueHidInfoNative>> outList,
  Pointer<Size> outCount,
);
typedef HidDevicesDart = int Function(
  Pointer<NativeFunction<AllblueHidFilterNative>> filter,
  Pointer<Void> userData,
  Pointer<Pointer<AllblueHidInfoNative>> outList,
  Pointer<Size> outCount,
);

typedef _DevicesFreeNative = Void Function(
  Pointer<AllblueHidInfoNative> ptr,
  Size count,
);
typedef HidDevicesFreeDart = void Function(
  Pointer<AllblueHidInfoNative> ptr,
  int count,
);

typedef _DiscoverWatcherOpenNative = Int32 Function(
  Size queueCapacity,
  Pointer<NativeFunction<AllblueHidDoorbellNative>> onReadable,
  Pointer<Void> userData,
  Pointer<Pointer<AllblueHidDiscoverWatcher>> out,
);
typedef HidDiscoverWatcherOpenDart = int Function(
  int queueCapacity,
  Pointer<NativeFunction<AllblueHidDoorbellNative>> onReadable,
  Pointer<Void> userData,
  Pointer<Pointer<AllblueHidDiscoverWatcher>> out,
);

typedef _DiscoverWatcherTryNextNative = Int32 Function(
  Pointer<AllblueHidDiscoverWatcher> watcher,
  Pointer<Pointer<AllblueHidInfoNative>> out,
);
typedef HidDiscoverWatcherTryNextDart = int Function(
  Pointer<AllblueHidDiscoverWatcher> watcher,
  Pointer<Pointer<AllblueHidInfoNative>> out,
);

typedef _DiscoverWatcherCloseNative = Void Function(
  Pointer<AllblueHidDiscoverWatcher> watcher,
);
typedef HidDiscoverWatcherCloseDart = void Function(
  Pointer<AllblueHidDiscoverWatcher> watcher,
);

typedef _WatcherOpenNative = Int32 Function(
  Pointer<AllblueHidDevice> dev,
  Size queueCapacity,
  Pointer<NativeFunction<AllblueHidDoorbellNative>> onReadable,
  Pointer<Void> userData,
  Pointer<Pointer<AllblueHidWatcher>> out,
);
typedef HidWatcherOpenDart = int Function(
  Pointer<AllblueHidDevice> dev,
  int queueCapacity,
  Pointer<NativeFunction<AllblueHidDoorbellNative>> onReadable,
  Pointer<Void> userData,
  Pointer<Pointer<AllblueHidWatcher>> out,
);

typedef _WatcherTryReadNative = Int32 Function(
  Pointer<AllblueHidWatcher> watcher,
  Pointer<Uint8> outReportId,
  Pointer<Uint8> buf,
  Size cap,
  Pointer<Size> outLen,
);
typedef HidWatcherTryReadDart = int Function(
  Pointer<AllblueHidWatcher> watcher,
  Pointer<Uint8> outReportId,
  Pointer<Uint8> buf,
  int cap,
  Pointer<Size> outLen,
);

typedef _WatcherCloseNative = Void Function(Pointer<AllblueHidWatcher> watcher);
typedef HidWatcherCloseDart = void Function(Pointer<AllblueHidWatcher> watcher);

/// Direct C ABI symbol bindings for `c/include/allblue/allblue_hid.h`.
final class AllblueHidBindings {
  AllblueHidBindings(DynamicLibrary lib)
      : lastErrorMessage =
            lib.lookupFunction<_LastErrorNative, HidLastErrorDart>(
          'allblue_hid_last_error_message',
        ),
        openCustom = lib.lookupFunction<_OpenCustomNative, HidOpenCustomDart>(
          'allblue_hid_open_custom',
        ),
        inputSinkPush =
            lib.lookupFunction<_InputSinkPushNative, HidInputSinkPushDart>(
          'allblue_hid_input_sink_push',
        ),
        inputSinkDisconnect = lib.lookupFunction<_InputSinkDisconnectNative,
            HidInputSinkDisconnectDart>('allblue_hid_input_sink_disconnect'),
        inputSinkFree =
            lib.lookupFunction<_InputSinkFreeNative, HidInputSinkFreeDart>(
          'allblue_hid_input_sink_free',
        ),
        open = lib.lookupFunction<_OpenNative, HidOpenDart>('allblue_hid_open'),
        openAndroidFd =
            lib.lookupFunction<_OpenAndroidFdNative, HidOpenAndroidFdDart>(
          'allblue_hid_open_android_fd',
        ),
        close =
            lib.lookupFunction<_CloseNative, HidCloseDart>('allblue_hid_close'),
        free = lib.lookupFunction<_FreeNative, HidFreeDart>('allblue_hid_free'),
        freeNative = lib.lookup<NativeFinalizerFunction>('allblue_hid_free'),
        writeOutputReport =
            lib.lookupFunction<_WriteOutputNative, HidWriteOutputDart>(
          'allblue_hid_write_output_report',
        ),
        readInputReport =
            lib.lookupFunction<_ReadInputNative, HidReadInputDart>(
          'allblue_hid_read_input_report',
        ),
        clearReadBuffer =
            lib.lookupFunction<_ClearReadBufferNative, HidClearReadBufferDart>(
          'allblue_hid_clear_read_buffer',
        ),
        sendFeatureReport =
            lib.lookupFunction<_SendFeatureNative, HidSendFeatureDart>(
          'allblue_hid_send_feature_report',
        ),
        getFeatureReport =
            lib.lookupFunction<_GetFeatureNative, HidGetFeatureDart>(
          'allblue_hid_get_feature_report',
        ),
        devices = lib.lookupFunction<_DevicesNative, HidDevicesDart>(
          'allblue_hid_devices',
        ),
        devicesFree =
            lib.lookupFunction<_DevicesFreeNative, HidDevicesFreeDart>(
          'allblue_hid_devices_free',
        ),
        discoverWatcherOpen = lib.lookupFunction<_DiscoverWatcherOpenNative,
            HidDiscoverWatcherOpenDart>('allblue_hid_discover_watcher_open'),
        discoverWatcherTryNext = lib.lookupFunction<
            _DiscoverWatcherTryNextNative, HidDiscoverWatcherTryNextDart>(
          'allblue_hid_discover_watcher_try_next',
        ),
        discoverWatcherClose = lib.lookupFunction<_DiscoverWatcherCloseNative,
            HidDiscoverWatcherCloseDart>('allblue_hid_discover_watcher_close'),
        watcherOpen =
            lib.lookupFunction<_WatcherOpenNative, HidWatcherOpenDart>(
          'allblue_hid_watcher_open',
        ),
        watcherTryRead =
            lib.lookupFunction<_WatcherTryReadNative, HidWatcherTryReadDart>(
          'allblue_hid_watcher_try_read',
        ),
        watcherClose =
            lib.lookupFunction<_WatcherCloseNative, HidWatcherCloseDart>(
          'allblue_hid_watcher_close',
        );

  final HidLastErrorDart lastErrorMessage;
  final HidOpenCustomDart openCustom;
  final HidInputSinkPushDart inputSinkPush;
  final HidInputSinkDisconnectDart inputSinkDisconnect;
  final HidInputSinkFreeDart inputSinkFree;
  final HidOpenDart open;
  final HidOpenAndroidFdDart openAndroidFd;
  final HidCloseDart close;
  final HidFreeDart free;
  final Pointer<NativeFinalizerFunction> freeNative;
  final HidWriteOutputDart writeOutputReport;
  final HidReadInputDart readInputReport;
  final HidClearReadBufferDart clearReadBuffer;
  final HidSendFeatureDart sendFeatureReport;
  final HidGetFeatureDart getFeatureReport;
  final HidDevicesDart devices;
  final HidDevicesFreeDart devicesFree;
  final HidDiscoverWatcherOpenDart discoverWatcherOpen;
  final HidDiscoverWatcherTryNextDart discoverWatcherTryNext;
  final HidDiscoverWatcherCloseDart discoverWatcherClose;
  final HidWatcherOpenDart watcherOpen;
  final HidWatcherTryReadDart watcherTryRead;
  final HidWatcherCloseDart watcherClose;
}
