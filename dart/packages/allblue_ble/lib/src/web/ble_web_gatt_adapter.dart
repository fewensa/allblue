part of 'ble_web_interop.dart';

final class _BrowserBleGattAdapter
    implements
        BleWebGattFlowSupport,
        BleWebGattOperations,
        FrameWriteDriver,
        BleWebTargetedWriter {
  _BrowserBleGattAdapter({
    required _JsBluetoothDevice device,
    required _JsBluetoothRemoteGattServer server,
    required this.service,
    required _JsBluetoothRemoteGattCharacteristic writeChar,
    required _JsBluetoothRemoteGattCharacteristic? notifyChar,
    required _JsBluetoothRemoteGattCharacteristic? flowChar,
    required bool writeWithResponse,
    required this.profile,
  })  : _device = device,
        _server = server,
        _writeChar = writeChar,
        _notifyChar = notifyChar,
        _flowChar = flowChar,
        _writeWithResponse = writeWithResponse;

  final _JsBluetoothRemoteGattService service;
  final _JsBluetoothDevice _device;
  final _JsBluetoothRemoteGattServer _server;
  final _JsBluetoothRemoteGattCharacteristic _writeChar;
  final _JsBluetoothRemoteGattCharacteristic? _notifyChar;
  final _JsBluetoothRemoteGattCharacteristic? _flowChar;

  @override
  bool get hasFlowCharacteristic => _flowChar != null;
  final bool _writeWithResponse;
  @override
  final BleProfileInfo profile;

  @override
  Future<Uint8List> readValue(String uuid, String? service) =>
      _readGatt(_server, uuid, service);

  final StreamController<Uint8List> _notifications =
      StreamController<Uint8List>.broadcast();
  final StreamController<Uint8List> _flowNotifications =
      StreamController<Uint8List>.broadcast();
  final StreamController<void> _disconnects =
      StreamController<void>.broadcast();

  JSFunction? _notifyListener;
  JSFunction? _flowListener;
  JSFunction? _disconnectListener;

  Future<void> start() async {
    void onDisconnect(_JsEvent _) {
      if (!_disconnects.isClosed) {
        _disconnects.add(null);
      }
    }

    _disconnectListener = onDisconnect.toJS;
    _device.addEventListener('gattserverdisconnected', _disconnectListener!);

    final notify = _notifyChar;
    if (notify != null) {
      void onNotify(_JsEvent event) {
        final target = event.target as _JsBluetoothRemoteGattCharacteristic?;
        final value = target?.value;
        if (value != null && !_notifications.isClosed) {
          _notifications.add(_viewBytes(value));
        }
      }

      _notifyListener = onNotify.toJS;
      notify.addEventListener('characteristicvaluechanged', _notifyListener!);
      await notify.startNotifications().toALLBlueFuture;
    }

    final flow = _flowChar;
    if (flow != null) {
      void onFlow(_JsEvent event) {
        final target = event.target as _JsBluetoothRemoteGattCharacteristic?;
        final value = target?.value;
        if (value != null && !_flowNotifications.isClosed) {
          _flowNotifications.add(_viewBytes(value));
        }
      }

      _flowListener = onFlow.toJS;
      flow.addEventListener('characteristicvaluechanged', _flowListener!);
      await flow.startNotifications().toALLBlueFuture;
    }
  }

  @override
  int get maxPacketSize => 20;

  @override
  Future<void> sendFrame(Uint8List frame) async {
    await sendTrackedFrame(frame, () {});
  }

  @override
  WriteConfirmation get confirmation => _writeWithResponse
      ? WriteConfirmation.peerAcknowledged
      : WriteConfirmation.osAccepted;
  @override
  Future<int> sendTrackedFrame(Uint8List frame, void Function() submitted) =>
      _GattWrite(_writeChar, _writeWithResponse)
          .sendTrackedFrame(frame, submitted);

  @override
  Future<FrameWriteDriver> selectWriteTarget(
      String? characteristicUuid, bool? withResponse) async {
    var target = _writeChar;
    final id = characteristicUuid == null
        ? target.uuid
        : browserBluetoothUuid(characteristicUuid);
    if (id != target.uuid) {
      final chars = (await service.getCharacteristics().toALLBlueFuture).toDart;
      final found = chars.where((c) => c.uuid == id).firstOrNull;
      if (found == null) {
        throw const ALLBlueNotFoundException(
            'Unknown characteristic in selected service');
      }
      target = found;
    }
    final response = _writeProperty(target,
        withResponse ?? (id == _writeChar.uuid ? _writeWithResponse : null));
    if (response == null) {
      throw const ALLBlueUnsupportedException(
          'Requested write property unavailable');
    }
    return _GattWrite(target, response);
  }

  @override
  Stream<Uint8List> get notifications => _notifications.stream;

  @override
  Stream<Uint8List> get flowNotifications => _flowNotifications.stream;

  @override
  Stream<void> get disconnects => _disconnects.stream;

  @override
  Future<void> close() async {
    if (_disconnectListener != null) {
      _device.removeEventListener(
        'gattserverdisconnected',
        _disconnectListener!,
      );
      _disconnectListener = null;
    }
    final notify = _notifyChar;
    if (notify != null && _notifyListener != null) {
      notify.removeEventListener(
          'characteristicvaluechanged', _notifyListener!);
      _notifyListener = null;
      try {
        await notify.stopNotifications().toALLBlueFuture;
      } on Object {
        // Ignore teardown errors when already disconnected.
      }
    }
    final flow = _flowChar;
    if (flow != null && _flowListener != null) {
      flow.removeEventListener('characteristicvaluechanged', _flowListener!);
      _flowListener = null;
      try {
        await flow.stopNotifications().toALLBlueFuture;
      } on Object {
        // Ignore teardown errors when already disconnected.
      }
    }
    if (_server.connected) {
      _server.disconnect();
    }
    await _notifications.close();
    await _flowNotifications.close();
    await _disconnects.close();
  }
}

final class _GattWrite implements FrameWriteDriver {
  _GattWrite(this.target, this.response);
  final _Char target;
  final bool response;
  @override
  WriteConfirmation get confirmation => response
      ? WriteConfirmation.peerAcknowledged
      : WriteConfirmation.osAccepted;
  @override
  Future<int> sendTrackedFrame(
      Uint8List bytes, void Function() submitted) async {
    final pending = response
        ? target.writeValueWithResponse(bytes.toJS)
        : target.writeValueWithoutResponse(bytes.toJS);
    submitted();
    await pending.toALLBlueFuture;
    return bytes.length;
  }
}
