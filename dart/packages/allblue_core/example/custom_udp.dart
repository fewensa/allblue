import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:allblue_core/allblue_core.dart';

/// Adapts a socket the application already opened and configured.
final class ExistingUdpDriver implements CustomDriver {
  ExistingUdpDriver(this.socket, this.peer, this.port) {
    _events = socket.listen((event) {
      if (event != RawSocketEvent.read) return;
      Datagram? message;
      while ((message = socket.receive()) != null) {
        final datagram = message!;
        _sink?.packet(ALLBluePacket(datagram.data,
            remoteIp: datagram.address.address, remotePort: datagram.port));
      }
    }, onError: (Object error) {
      _sink?.disconnect(DisconnectReason(DisconnectKind.transportError,
          message: error.toString()));
    },
        onDone: () => _sink
            ?.disconnect(const DisconnectReason(DisconnectKind.peerClosed)));
  }

  final RawDatagramSocket socket;
  final InternetAddress peer;
  final int port;
  late final StreamSubscription<RawSocketEvent> _events;
  CustomDriverSink? _sink;

  @override
  DriverFraming get framing => DriverFraming.datagram;
  @override
  Transport get transport => Transport.net;
  @override
  int get maxPacketSize => 1472;
  @override
  WriteConfirmation get confirmation => WriteConfirmation.osAccepted;
  @override
  bool get observesSubmission => true;

  @override
  void attach(CustomDriverSink sink) => _sink = sink;
  @override
  void detach(CustomDriverSink sink) {
    if (identical(sink, _sink)) _sink = null;
  }

  @override
  int writePacket(Uint8List bytes, CustomPacketWrite operation) {
    final sent = socket.send(bytes, peer, port);
    if (sent != bytes.length) {
      throw const ALLBlueIoException('UDP socket not writable');
    }
    operation.submitted();
    return sent;
  }

  @override
  Future<void> close() async {
    socket.close();
    await _events.cancel();
  }
}

Future<void> main() async {
  final socket = await RawDatagramSocket.bind(InternetAddress.loopbackIPv4, 0);
  final driver = ExistingUdpDriver(socket, socket.address, socket.port);
  try {
    final channel = await ALLBlue.open(CustomEndpoint(driver: driver));
    try {
      final packet = channel.watchPackets().first;
      await channel.write(Uint8List.fromList([1, 2, 3]));
      final echo = await packet.timeout(const Duration(seconds: 2));
      stdout.writeln(
          'Received ${echo.data.length} bytes from ${echo.remoteIp}:${echo.remotePort}');
    } finally {
      await channel.close();
    }
  } finally {
    await driver.close();
  }
}
