/// Opt-in Dart VM TCP channels that expose their live dart:io Socket.
///
/// Import this library only on Dart VM and Flutter native targets. The regular
/// `allblue_net.dart` entrypoint remains safe to import on Web.
library;

export 'package:allblue_core/allblue_core.dart';

export 'allblue_net.dart';
export 'src/dart_tcp_channel.dart';
