import 'package:allblue_classic/allblue_classic.dart';
import 'package:allblue_core/allblue_core.dart';
import 'package:test/test.dart';

void main() {
  group('allblue_classic Web guard & transport surface', () {
    test('ClassicWebDriver throws UnsupportedError for open, devices, discover',
        () {
      const webDriver = ClassicWebDriver();

      expect(
        () => webDriver.open(
          const ClassicEndpoint(
            deviceId: 'AA:BB:CC:DD:EE:FF',
            sppUuid: kClassicSppUuid,
          ),
        ),
        throwsA(isA<UnsupportedError>()),
      );
      expect(
        () => webDriver.devices(transport: Transport.classic),
        throwsA(isA<UnsupportedError>()),
      );
      expect(
        () => webDriver.discover(transport: Transport.classic),
        throwsA(isA<UnsupportedError>()),
      );
    });

    test(
        'ALLBlueClassic propagates ClassicWebDriver UnsupportedError via ALLBlue',
        () {
      ALLBlue.registerRuntime(const ClassicWebDriver());
      try {
        expect(
          () => ALLBlueClassic.open(
            const ClassicEndpoint(deviceId: '00:11:22:33:44:55'),
          ),
          throwsA(isA<UnsupportedError>()),
        );
        expect(
          () => ALLBlueClassic.devices(),
          throwsA(isA<UnsupportedError>()),
        );
        expect(
          () => ALLBlueClassic.discover(),
          throwsA(isA<UnsupportedError>()),
        );
      } finally {
        ALLBlue.registerRuntime(null);
      }
    });
  });
}
