import '../accessory_event.dart';
import '../exception.dart';

Future<void> showNativeAccessoryPicker(Duration timeout) async {
  throw const ALLBlueUnsupportedException(
      'ExternalAccessory picker unavailable');
}

Stream<AccessoryEvent> watchNativeAccessories() =>
    Stream.error(const ALLBlueUnsupportedException(
        'ExternalAccessory observation unavailable'));
