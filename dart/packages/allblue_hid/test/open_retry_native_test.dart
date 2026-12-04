@TestOn('vm')
library;

import 'dart:io';

import 'package:allblue_hid/allblue_hid.dart';
import 'package:test/test.dart';

void main() {
  const valid = HidOpenRetry(
    maxAttempts: 2,
    delay: Duration(milliseconds: 25),
    timeout: Duration(seconds: 1),
  );

  test('native HID cancellation before open suppresses acquisition', () async {
    final token = HidOpenCancelToken()..cancel();
    await expectLater(
      ALLBlueHidDevice.openPath('missing', retry: valid, cancelToken: token),
      throwsA(isA<ALLBlueHidCancelledException>()),
    );
  });

  test('native controlled open preserves a missing collection error', () async {
    await expectLater(
      ALLBlueHidDevice.openPath('', retry: valid),
      throwsA(isA<ALLBlueHidNotFoundException>()),
    );
  }, skip: !Platform.isLinux);
}
