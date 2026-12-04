import 'dart:typed_data';
import 'package:allblue/allblue.dart';

Future<void> main() async {
  final rows = await ALLBlue.devices(transport: Transport.usb);
  for (final tag in ['A', 'B']) {
    final endpoint = rows.singleWhere((d) => d.id.contains('&${tag * 3}&')).toEndpoint();
    final channel = await ALLBlue.open(endpoint);
    try {
      await channel.write(Uint8List.fromList([0x53]));
      if ((await channel.readExact(1)).single != tag.codeUnitAt(0)) {
        throw StateError('Wrong USB receipt');
      }
    } finally { await channel.close(); }
    if (tag == 'A') {
      try {
        await (await ALLBlue.open(endpoint)).close();
        throw StateError('Stale selector opened');
      } on ALLBlueNotFoundException { /* expected after fixture detach */ }
    }
  }
}
