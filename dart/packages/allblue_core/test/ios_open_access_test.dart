import 'package:allblue_core/allblue_core.dart';
import 'package:allblue_core/src/access.dart' show prepareOpenAccessForHost;
import 'package:test/test.dart';

final class _UdpRuntime implements ALLBlueRuntime, ALLBlueAccessRuntime {
  _UdpRuntime(this.associated);

  final bool associated;
  final queries = <ALLBlueEndpoint>[];

  @override
  Future<AccessResult> accessStatus(AccessRequest request) async {
    final endpoint = request.endpoint!;
    queries.add(endpoint);
    if (endpoint is! UdpEndpoint) {
      return const AccessResult(AccessStatus.unsupported);
    }
    if (endpoint.remoteHost == '127.0.0.1' && associated) {
      return AccessResult.ready(endpoint);
    }
    return const AccessResult(AccessStatus.requiresOperation);
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void main() {
  for (final associated in [true, false]) {
    test('iOS UDP-only hotspot preflight with association ready = $associated',
        () async {
      const wifi = WifiHotspotConfig(ssid: SsidMatch.exact('Printer'));
      const endpoint = UdpEndpoint(
          remoteHost: 'printer.local', remotePort: 9100, wifi: wifi);
      final runtime = _UdpRuntime(associated);
      final open = prepareOpenAccessForHost(runtime, endpoint,
          interactive: false, isIOS: true);
      if (associated) {
        expect(await open, same(endpoint));
      } else {
        await expectLater(open, throwsA(isA<ALLBluePermissionException>()));
      }
      expect(runtime.queries, hasLength(2));
      expect(runtime.queries.first, same(endpoint));
      final probe = runtime.queries.last as UdpEndpoint;
      expect((probe.remoteHost, probe.remotePort, probe.wifi),
          ('127.0.0.1', 1, wifi));
    });
  }
}
