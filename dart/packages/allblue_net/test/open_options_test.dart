import 'package:allblue_core/allblue_core.dart'
    show ALLBlue, ALLBlueEndpoint, ALLBlueRuntime, OpenOptionsRuntime;
import 'package:allblue_net/allblue_net.dart';
import 'package:test/test.dart';

final class _RecordingRuntime implements ALLBlueRuntime, OpenOptionsRuntime {
  late (ALLBlueEndpoint, bool, OpenRetry?, OpenCancelToken?) received;

  @override
  Future<ALLBlueChannel> openWithOptions(
    ALLBlueEndpoint endpoint, {
    bool interactive = false,
    OpenRetry? retry,
    OpenCancelToken? cancelToken,
  }) async {
    received = (endpoint, interactive, retry, cancelToken);
    throw StateError('Reached the test runtime');
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void main() {
  test('Net open forwards the endpoint, interaction, retry and cancellation',
      () async {
    final runtime = _RecordingRuntime();
    ALLBlue.registerRuntime(runtime);
    addTearDown(() => ALLBlue.registerRuntime(null));
    const endpoint = TcpEndpoint(host: 'printer.local', port: 9100);
    const retry = OpenRetry(
        maxAttempts: 2, delay: Duration.zero, timeout: Duration(seconds: 1));
    final token = OpenCancelToken();

    await expectLater(ALLBlueNet.open(endpoint), throwsStateError);
    expect(runtime.received, (endpoint, false, null, null));
    await expectLater(
        ALLBlueNet.open(endpoint,
            interactive: true, retry: retry, cancelToken: token),
        throwsStateError);
    expect(runtime.received, (endpoint, true, retry, token));
  });
}
