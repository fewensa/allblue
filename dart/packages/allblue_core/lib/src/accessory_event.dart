import 'device.dart';

/// ExternalAccessory notification carrying the exact device and MFi protocols.
final class AccessoryEvent {
  const AccessoryEvent({required this.attached, required this.device});
  final bool attached;
  final ALLBlueDevice device;
}
