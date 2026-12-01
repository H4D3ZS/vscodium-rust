import 'dart:convert';
import 'dart:io';

import 'package:path/path.dart' as p;

import '../../../core/domain/app_failure.dart';

const maxTextFileBytes = 1 << 20;

int _writeCount = 0;

/// Converts file system exceptions into [AppFailure].
Future<T> guardFiles<T>(Future<T> Function() action) async {
  try {
    return await action();
  } on FileSystemException catch (error) {
    final reason = error.osError?.message ?? error.message;
    throw AppFailure('File operation failed: $reason');
  }
}

Future<String> readTextFile(File file) async {
  if (await file.length() > maxTextFileBytes) {
    throw const AppFailure('Files over 1 MB cannot be opened.');
  }
  final bytes = await file.readAsBytes();
  try {
    if (!bytes.contains(0)) return utf8.decode(bytes);
  } on FormatException {
    // Reported below.
  }
  throw const AppFailure('This is not a UTF-8 text file.');
}

/// Writes through a temporary file so a crash cannot leave half a file.
Future<void> writeTextFile(File file, String content) async {
  final bytes = utf8.encode(content);
  if (bytes.length > maxTextFileBytes) {
    throw const AppFailure('Files over 1 MB cannot be saved.');
  }
  // Unique per write, so overlapping saves cannot take each other's file.
  final temporary = File(
    p.join(
      file.parent.path,
      '.${p.basename(file.path)}.${_writeCount++}.vsc-tmp',
    ),
  );
  try {
    await temporary.writeAsBytes(bytes, flush: true);
    await temporary.rename(file.path);
  } finally {
    if (await temporary.exists()) await temporary.delete();
  }
}
