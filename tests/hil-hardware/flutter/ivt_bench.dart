import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../../../dart/packages/allblue_ble/example/ivt_workload.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  const id = String.fromEnvironment('BLE_ID');
  const asset = String.fromEnvironment('PAYLOAD_ASSET');
  final payload = asset.isEmpty
      ? base64Decode(const String.fromEnvironment('PAYLOAD_BASE64'))
      : Uint8List.sublistView(await rootBundle.load(asset));
  if (id.isEmpty || payload.isEmpty)
    throw ArgumentError('Supply BLE_ID and a payload');
  await runIvtWorkload(
    deviceId: id,
    payload: payload,
    stallTimeout: const Duration(
      milliseconds: int.fromEnvironment('STALL_MS', defaultValue: 3000),
    ),
    fallback: const bool.fromEnvironment('FALLBACK'),
    record: (event) => print(jsonEncode(event)),
  );
}
