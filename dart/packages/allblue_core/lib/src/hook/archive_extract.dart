import 'dart:io';

import 'package:archive/archive.dart';
import 'package:crypto/crypto.dart';
import 'package:path/path.dart' as p;

/// Exception thrown when an archive violates path or payload safety rules.
final class ArchiveSafetyException implements Exception {
  const ArchiveSafetyException(this.message);

  final String message;

  @override
  String toString() => 'ArchiveSafetyException: $message';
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

/// Validates an archive member path against traversal and reserved components.
List<String> validateSafeArchivePath(String rawName) {
  if (rawName.isEmpty || rawName.contains('\\')) {
    throw ArchiveSafetyException('Unsafe archive path: $rawName');
  }
  final normalized = rawName.endsWith('/')
      ? rawName.substring(0, rawName.length - 1)
      : rawName;
  if (normalized.isEmpty || normalized == '.') {
    return const [];
  }
  if (normalized.startsWith('/')) {
    throw ArchiveSafetyException('Absolute archive path: $rawName');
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
      throw ArchiveSafetyException('Unsafe archive component: $rawName');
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

/// Computes the lowercase hex SHA-256 digest of [file].
Future<String> sha256File(File file) async {
  final digest = await sha256.bind(file.openRead()).first;
  return digest.toString();
}

/// Extracts a verified `.tar.gz`, `.zip`, or `.aar` archive into [destination].
///
/// Rejects path traversal, symlinks escaping the extraction root, duplicate
/// case-insensitive paths, `.complete` collisions, and missing [requiredPath].
Future<void> extractVerifiedArchive({
  required File archiveFile,
  required Directory destination,
  required bool isTarGz,
  required String requiredPath,
  bool onlyRequired = false,
}) async {
  final bytes = await archiveFile.readAsBytes();
  final Archive archive;
  if (isTarGz) {
    final tarBytes = const GZipDecoder().decodeBytes(bytes);
    archive = TarDecoder().decodeBytes(tarBytes);
  } else {
    archive = ZipDecoder().decodeBytes(bytes);
  }

  final seen = <String>{};
  final writtenFiles = <String>{};
  final directories = <String>{};
  final destRoot = p.canonicalize(destination.path);

  for (final entry in archive) {
    final parts = validateSafeArchivePath(entry.name);
    if (parts.isEmpty) {
      if (entry.isDirectory) {
        continue;
      }
      throw ArchiveSafetyException('Empty file path in archive');
    }
    if (parts.first.toLowerCase() == '.complete') {
      throw ArchiveSafetyException('Reserved .complete path in archive');
    }
    final relPosix = parts.join('/');
    if (onlyRequired && relPosix != requiredPath) continue;
    final key = relPosix.toLowerCase();
    if (!seen.add(key)) {
      throw ArchiveSafetyException('Duplicate archive path: $relPosix');
    }
    if (entry.isSymbolicLink) {
      final linkTarget = entry.symbolicLink ?? '';
      validateSafeArchivePath(linkTarget);
      throw ArchiveSafetyException('Symlinks are not permitted: $relPosix');
    }
    final targetPath = p.joinAll([destRoot, ...parts]);
    if (!p.isWithin(destRoot, targetPath)) {
      throw ArchiveSafetyException('Archive path escapes root: $relPosix');
    }
    if (entry.isDirectory) {
      directories.add(relPosix);
      continue;
    }
    final outFile = File(targetPath);
    await outFile.parent.create(recursive: true);
    final content = entry.content;
    await outFile.writeAsBytes(content, flush: true);
    writtenFiles.add(relPosix);
  }

  for (final dir in directories) {
    final outDir = Directory(p.joinAll([destRoot, ...dir.split('/')]));
    await outDir.create(recursive: true);
  }

  final normalizedRequired = requiredPath.replaceAll('\\', '/');
  if (!writtenFiles.contains(normalizedRequired)) {
    throw ArchiveSafetyException(
      'Missing required payload $normalizedRequired in ${archiveFile.path}',
    );
  }
}
