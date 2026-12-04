import '../ble_channel.dart';

Future<BleAdapterState> nativeBleAdapterState() async =>
    BleAdapterState.unsupported;
Stream<BleAdapterState> nativeBleAdapterChanges() =>
    Stream.value(BleAdapterState.unsupported);
