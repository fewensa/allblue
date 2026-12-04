import 'device.dart';
import 'endpoint.dart';
import 'exception.dart';
import 'runtime.dart';
import 'transport.dart';

enum AccessOperation { discover, open, select, pair }

enum AccessStatus {
  ready,
  permissionNeeded,
  selectionNeeded,
  pairingNeeded,
  poweredOff,
  denied,
  unsupported,
  requiresOperation,
  unknown,
  cancelled,
  timeout,
  missingConfiguration,
  unavailable,
}

/// One operation and its exact endpoint or discovery transport.
final class AccessRequest {
  const AccessRequest.discover(this.transport)
      : operation = AccessOperation.discover,
        endpoint = null;
  AccessRequest.open(ALLBlueEndpoint target)
      : this._(AccessOperation.open, target);
  AccessRequest.select(ALLBlueEndpoint template)
      : this._(AccessOperation.select, template);
  AccessRequest.pair(ClassicEndpoint target)
      : this._(AccessOperation.pair, target);
  AccessRequest._(this.operation, ALLBlueEndpoint target)
      : endpoint = target,
        transport = target.transport;

  final AccessOperation operation;
  final Transport transport;
  final ALLBlueEndpoint? endpoint;
}

final class AccessResult {
  const AccessResult.ready([this.endpoint])
      : status = AccessStatus.ready,
        message = null;
  const AccessResult(this.status, [this.message]) : endpoint = null;

  final AccessStatus status;
  final ALLBlueEndpoint? endpoint;
  final String? message;

  void require({bool interactive = false}) {
    final text = message ?? 'Device access: ${status.name}';
    switch (status) {
      case AccessStatus.ready:
        return;
      case AccessStatus.requiresOperation when interactive:
        return;
      case AccessStatus.unsupported:
        throw ALLBlueUnsupportedException(text);
      case AccessStatus.cancelled:
        throw ALLBlueCancelledException(text);
      case AccessStatus.timeout:
        throw ALLBlueTimeoutException(text);
      case AccessStatus.unavailable:
        throw ALLBlueNotFoundException(text);
      case AccessStatus.poweredOff:
        throw ALLBlueDisconnectedException(text);
      case AccessStatus.unknown:
        throw ALLBlueIoException(text);
      default:
        throw ALLBluePermissionException(text);
    }
  }
}

/// Optional interface for pluggable runtimes. Status calls must remain silent.
abstract interface class ALLBlueAccessRuntime {
  Future<AccessResult> requestAccess(AccessRequest request);
  Future<AccessResult> accessStatus(AccessRequest request);
}

Future<AccessResult> runtimeAccess(
    ALLBlueRuntime runtime, AccessRequest request,
    {required bool interactive}) {
  if (runtime is ALLBlueAccessRuntime) {
    final provider = runtime as ALLBlueAccessRuntime;
    return interactive
        ? provider.requestAccess(request)
        : provider.accessStatus(request);
  }
  return Future.value(const AccessResult(
      AccessStatus.unknown, 'Runtime exposes no access query'));
}

Future<ALLBlueEndpoint> prepareOpenAccess(
    ALLBlueRuntime runtime, ALLBlueEndpoint endpoint,
    {required bool interactive}) async {
  if (runtime is! ALLBlueAccessRuntime) return endpoint;
  final result = await runtimeAccess(runtime, AccessRequest.open(endpoint),
      interactive: interactive);
  result.require(interactive: interactive);
  if (result.status == AccessStatus.requiresOperation) return endpoint;
  return result.endpoint ??
      (throw const ALLBlueInvalidArgException('Missing prepared endpoint'));
}

/// A runtime that can authorize discovery while the user activation is live.
abstract interface class InteractiveDiscoveryRuntime {
  Stream<ALLBlueDevice> discoverWithAccess({
    required Transport transport,
    required bool interactive,
    DeviceFilter? filter,
    int queueCapacity = 256,
  });
}
