import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

/// Exception thrown when an archive violates path or payload safety rules.
final class HidArchiveSafetyException implements Exception {
  const HidArchiveSafetyException(this.message);

  final String message;

  @override
  String toString() => 'HidArchiveSafetyException: $message';
}

const _windowsReservedNames = <String>{
  'con',
  'prn',
  'aux',
  'nul',
  'com1',
  'com2',
  'com3',
  'com4',
  'com5',
  'com6',
  'com7',
  'com8',
  'com9',
  'lpt1',
  'lpt2',
  'lpt3',
  'lpt4',
  'lpt5',
  'lpt6',
  'lpt7',
  'lpt8',
  'lpt9',
};

/// Joins path segments with the host OS separator.
String joinPath(List<String> segments) {
  final sep = Platform.pathSeparator;
  final out = <String>[];
  for (final raw in segments) {
    if (raw.isEmpty) {
      continue;
    }
    var part = raw;
    if (out.isNotEmpty) {
      while (part.startsWith('/') || part.startsWith('\\')) {
        part = part.substring(1);
      }
    }
    while (part.length > 1 && (part.endsWith('/') || part.endsWith('\\'))) {
      part = part.substring(0, part.length - 1);
    }
    if (part.isNotEmpty) {
      out.add(part);
    }
  }
  return out.join(sep);
}

/// Validates an archive member path against traversal and reserved components.
List<String> validateSafeArchivePath(String rawName) {
  if (rawName.isEmpty || rawName.contains('\\')) {
    throw HidArchiveSafetyException('Unsafe archive path: $rawName');
  }
  final normalized = rawName.endsWith('/')
      ? rawName.substring(0, rawName.length - 1)
      : rawName;
  if (normalized.isEmpty || normalized == '.') {
    return const <String>[];
  }
  if (normalized.startsWith('/')) {
    throw HidArchiveSafetyException('Absolute archive path: $rawName');
  }
  final parts = <String>[];
  for (final part in normalized.split('/')) {
    if (part.isEmpty || part == '.') {
      continue;
    }
    if (part == '..' ||
        part.contains(':') ||
        part.endsWith(' ') ||
        part.endsWith('.') ||
        _hasControlChars(part) ||
        _isWindowsReserved(part)) {
      throw HidArchiveSafetyException('Unsafe archive component: $rawName');
    }
    parts.add(part);
  }
  return parts;
}

bool _hasControlChars(String value) {
  for (final unit in value.codeUnits) {
    if (unit < 32) {
      return true;
    }
  }
  return false;
}

bool _isWindowsReserved(String part) {
  final dot = part.indexOf('.');
  final base = (dot == -1 ? part : part.substring(0, dot)).toLowerCase();
  return _windowsReservedNames.contains(base);
}

final class _ArchiveEntry {
  const _ArchiveEntry({
    required this.name,
    required this.isDirectory,
    required this.isSymlink,
    required this.content,
  });

  final String name;
  final bool isDirectory;
  final bool isSymlink;
  final Uint8List content;
}

/// Extracts a verified `.tar.gz`, `.zip`, or `.aar` archive into [destination].
Future<void> extractVerifiedArchive({
  required File archiveFile,
  required Directory destination,
  required bool isTarGz,
  required String requiredPath,
  bool onlyRequired = false,
}) async {
  final rawBytes = await archiveFile.readAsBytes();
  final entries = isTarGz ? _decodeTarGz(rawBytes) : _decodeZip(rawBytes);

  final seen = <String>{};
  final writtenFiles = <String>{};
  final directories = <String>{};
  final destRoot = destination.absolute.path;

  for (final entry in entries) {
    final parts = validateSafeArchivePath(entry.name);
    if (parts.isEmpty) {
      if (entry.isDirectory) {
        continue;
      }
      throw const HidArchiveSafetyException('Empty file path in archive');
    }
    if (parts.first.toLowerCase() == '.complete') {
      throw const HidArchiveSafetyException(
        'Reserved .complete path in archive',
      );
    }
    final relPosix = parts.join('/');
    if (onlyRequired && relPosix != requiredPath) continue;
    final key = relPosix.toLowerCase();
    if (!seen.add(key)) {
      throw HidArchiveSafetyException('Duplicate archive path: $relPosix');
    }
    if (entry.isSymlink) {
      throw HidArchiveSafetyException('Symlinks are not permitted: $relPosix');
    }
    if (entry.isDirectory) {
      directories.add(relPosix);
      continue;
    }
    final outFile = File(joinPath(<String>[destRoot, ...parts]));
    await outFile.parent.create(recursive: true);
    await outFile.writeAsBytes(entry.content, flush: true);
    writtenFiles.add(relPosix);
  }

  for (final dir in directories) {
    final outDir = Directory(joinPath(<String>[destRoot, ...dir.split('/')]));
    await outDir.create(recursive: true);
  }

  final normalizedRequired = requiredPath.replaceAll('\\', '/');
  if (!writtenFiles.contains(normalizedRequired)) {
    throw HidArchiveSafetyException(
      'Missing required payload $normalizedRequired in ${archiveFile.path}',
    );
  }
}

List<_ArchiveEntry> _decodeTarGz(Uint8List gzipBytes) {
  final tarBytes = Uint8List.fromList(gzip.decode(gzipBytes));
  final entries = <_ArchiveEntry>[];
  var offset = 0;
  String? pendingLongName;

  while (offset + 512 <= tarBytes.length) {
    var allZero = true;
    for (var i = 0; i < 512; i++) {
      if (tarBytes[offset + i] != 0) {
        allZero = false;
        break;
      }
    }
    if (allZero) {
      break;
    }

    final rawName = _readNullTermAscii(tarBytes, offset, 100);
    final sizeStr = _readNullTermAscii(tarBytes, offset + 124, 12).trim();
    final size = sizeStr.isEmpty ? 0 : int.parse(sizeStr, radix: 8);
    final typeFlag = tarBytes[offset + 156];
    final prefix = _readNullTermAscii(tarBytes, offset + 345, 155);
    final dataStart = offset + 512;
    final dataEnd = dataStart + size;
    if (dataEnd > tarBytes.length) {
      throw const HidArchiveSafetyException('Truncated tar archive');
    }

    final payload = Uint8List.sublistView(tarBytes, dataStart, dataEnd);
    final paddedBlocks = (size + 511) ~/ 512;
    offset = dataStart + paddedBlocks * 512;

    if (typeFlag == 0x4c /* 'L' GNU long name */) {
      pendingLongName = utf8.decode(payload).replaceAll('\x00', '');
      continue;
    }
    if (typeFlag == 0x78 /* 'x' PAX header */ ||
        typeFlag == 0x67 /* 'g' global PAX */) {
      continue;
    }

    final fullName =
        pendingLongName ?? (prefix.isEmpty ? rawName : '$prefix/$rawName');
    pendingLongName = null;

    final isDir = typeFlag == 0x35 /* '5' */ || fullName.endsWith('/');
    final isSymlink = typeFlag == 0x32 /* '2' */ || typeFlag == 0x31 /* '1' */;
    entries.add(
      _ArchiveEntry(
        name: fullName,
        isDirectory: isDir,
        isSymlink: isSymlink,
        content: isDir ? Uint8List(0) : Uint8List.fromList(payload),
      ),
    );
  }
  return entries;
}

String _readNullTermAscii(Uint8List bytes, int start, int maxLen) {
  var end = start;
  final limit = start + maxLen;
  while (end < limit && bytes[end] != 0) {
    end++;
  }
  return utf8.decode(Uint8List.sublistView(bytes, start, end));
}

List<_ArchiveEntry> _decodeZip(Uint8List bytes) {
  final view = ByteData.sublistView(bytes);
  // Locate End of Central Directory (0x06054b50).
  var eocd = -1;
  final minSearch = (bytes.length - 65557).clamp(0, bytes.length);
  for (var i = bytes.length - 22; i >= minSearch; i--) {
    if (view.getUint32(i, Endian.little) == 0x06054b50) {
      eocd = i;
      break;
    }
  }
  if (eocd == -1) {
    throw const HidArchiveSafetyException('Invalid ZIP archive: missing EOCD');
  }

  final cdCount = view.getUint16(eocd + 10, Endian.little);
  var cdOffset = view.getUint32(eocd + 16, Endian.little);
  final entries = <_ArchiveEntry>[];

  for (var i = 0; i < cdCount; i++) {
    if (cdOffset + 46 > bytes.length ||
        view.getUint32(cdOffset, Endian.little) != 0x02014b50) {
      throw const HidArchiveSafetyException('Corrupt ZIP central directory');
    }
    final method = view.getUint16(cdOffset + 10, Endian.little);
    final compressedSize = view.getUint32(cdOffset + 20, Endian.little);
    final nameLen = view.getUint16(cdOffset + 28, Endian.little);
    final extraLen = view.getUint16(cdOffset + 30, Endian.little);
    final commentLen = view.getUint16(cdOffset + 32, Endian.little);
    final extAttr = view.getUint32(cdOffset + 38, Endian.little);
    final localOffset = view.getUint32(cdOffset + 42, Endian.little);

    final name = utf8.decode(
      Uint8List.sublistView(bytes, cdOffset + 46, cdOffset + 46 + nameLen),
    );
    cdOffset += 46 + nameLen + extraLen + commentLen;

    final unixMode = (extAttr >>> 16) & 0xf000;
    final isSymlink = unixMode == 0xa000;
    final isDir = name.endsWith('/') || unixMode == 0x4000;

    if (localOffset + 30 > bytes.length ||
        view.getUint32(localOffset, Endian.little) != 0x04034b50) {
      throw const HidArchiveSafetyException('Corrupt ZIP local file header');
    }
    final localNameLen = view.getUint16(localOffset + 26, Endian.little);
    final localExtraLen = view.getUint16(localOffset + 28, Endian.little);
    final dataStart = localOffset + 30 + localNameLen + localExtraLen;
    final dataEnd = dataStart + compressedSize;
    if (dataEnd > bytes.length) {
      throw const HidArchiveSafetyException('Truncated ZIP entry data');
    }

    Uint8List content;
    if (isDir) {
      content = Uint8List(0);
    } else {
      final raw = Uint8List.sublistView(bytes, dataStart, dataEnd);
      if (method == 0) {
        content = Uint8List.fromList(raw);
      } else if (method == 8) {
        content = Uint8List.fromList(ZLibDecoder(raw: true).convert(raw));
      } else {
        throw HidArchiveSafetyException('Unsupported ZIP compression: $method');
      }
    }

    entries.add(
      _ArchiveEntry(
        name: name,
        isDirectory: isDir,
        isSymlink: isSymlink,
        content: content,
      ),
    );
  }
  return entries;
}
