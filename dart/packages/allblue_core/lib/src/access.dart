import 'dart:async';
import 'dart:io' show Platform;

import 'device.dart';
import 'endpoint.dart';
import 'exception.dart';
import 'runtime.dart';
import 'transport.dart';

enum AccessOperation { discover, open, select, pair, localNetwork }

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

enum PairingChallengeKind { requestPin, confirm, displayPin }

final class PairingChallenge {
  const PairingChallenge(this.kind, this.deviceId, {this.passkey, this.pin});

  final PairingChallengeKind kind;
  final String deviceId;
  final int? passkey;
  final String? pin;
}

enum PairingDecision { reject, accept, pin, cancel }

final class PairingReply {
  const PairingReply.reject() : this._(PairingDecision.reject);
  const PairingReply.accept() : this._(PairingDecision.accept);
  const PairingReply.pin(String pin) : this._(PairingDecision.pin, pin);
  const PairingReply.cancel() : this._(PairingDecision.cancel);
  const PairingReply._(this.decision, [this.pin]);

  final PairingDecision decision;
  final String? pin;
}

typedef PairingHandler = FutureOr<PairingReply> Function(PairingChallenge);

/// One operation, optionally with an endpoint or discovery transport.
final class AccessRequest {
  const AccessRequest.discover(this.transport)
      : operation = AccessOperation.discover,
        endpoint = null,
        pairingHandler = null,
        pairingTimeout = const Duration(seconds: 30);
  /// Check or request the host's Local Network access without a device target.
  const AccessRequest.localNetwork()
      : operation = AccessOperation.localNetwork,
        transport = Transport.all,
        endpoint = null,
        pairingHandler = null,
        pairingTimeout = const Duration(seconds: 30);
  AccessRequest.open(ALLBlueEndpoint target)
      : this._(AccessOperation.open, target);
  AccessRequest.select(ALLBlueEndpoint template)
      : this._(AccessOperation.select, template);
  AccessRequest.pair(
    ClassicEndpoint target, {
    PairingHandler? handler,
    Duration timeout = const Duration(seconds: 30),
  }) : this._(AccessOperation.pair, target,
            pairingHandler: handler, pairingTimeout: timeout);
  AccessRequest._(
    this.operation,
    ALLBlueEndpoint target, {
    this.pairingHandler,
    this.pairingTimeout = const Duration(seconds: 30),
  })  : endpoint = target,
        transport = target.transport;

  final AccessOperation operation;
  final Transport transport;
  final ALLBlueEndpoint? endpoint;
  final PairingHandler? pairingHandler;
  final Duration pairingTimeout;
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
      case AccessStatus.missingConfiguration:
        throw ALLBluePermissionException(message ?? 'Missing application configuration');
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
  if (request.operation == AccessOperation.localNetwork) {
    return Future.value(const AccessResult(AccessStatus.unsupported));
  }
  return Future.value(const AccessResult(
      AccessStatus.unknown, 'Runtime exposes no access query'));
}

Future<ALLBlueEndpoint> prepareOpenAccess(
    ALLBlueRuntime runtime, ALLBlueEndpoint endpoint,
    {required bool interactive}) =>
    prepareOpenAccessForHost(runtime, endpoint,
        interactive: interactive,
        isIOS: const bool.fromEnvironment('dart.library.io') && Platform.isIOS);

Future<ALLBlueEndpoint> prepareOpenAccessForHost(
    ALLBlueRuntime runtime, ALLBlueEndpoint endpoint,
    {required bool interactive, required bool isIOS}) async {
  if (runtime is! ALLBlueAccessRuntime) return endpoint;
  final result = await runtimeAccess(runtime, AccessRequest.open(endpoint),
      interactive: interactive);
  if (isIOS && !interactive && endpoint is NetEndpoint &&
      result.status == AccessStatus.requiresOperation) {
    final wifi = endpoint.wifi;
    if (wifi != null) {
      // A silent loopback status isolates the association prerequisite from LAN consent.
      final loopback = switch (endpoint) {
        UdpEndpoint() => UdpEndpoint(remoteHost: '127.0.0.1', remotePort: 1, wifi: wifi),
        TcpEndpoint() => TcpEndpoint(host: '127.0.0.1', port: 1, wifi: wifi),
      };
      final association = await runtimeAccess(runtime, AccessRequest.open(loopback),
          interactive: false);
      association.require();
    }
    return endpoint;
  }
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
