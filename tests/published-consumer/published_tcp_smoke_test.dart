import 'dart:io';
import 'dart:typed_data';

import 'package:allblue/allblue.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  testWidgets('published native assets exchange bytes over TCP', (tester) async {
    await tester.runAsync(() async {
      const timeout = Duration(seconds: 5);
      final server = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
      try {
        final accepted = server.first;
        final channel = await ALLBlue.open(
          TcpEndpoint(host: '127.0.0.1', port: server.port),
        );
        try {
          final peer = await accepted.timeout(timeout);
          try {
            await channel.write(Uint8List.fromList([0x41]));
            expect(await peer.first.timeout(timeout), orderedEquals([0x41]));
            peer.add([0x42]);
            await peer.flush();
            expect(await channel.readExact(1, timeout: timeout), orderedEquals([0x42]));
          } finally {
            peer.destroy();
          }
        } finally {
          await channel.close();
        }
      } finally {
        await server.close();
      }
    });
  });
}
