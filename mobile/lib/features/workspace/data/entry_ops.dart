import 'dart:io';

import 'package:path/path.dart' as p;

import '../../../core/domain/app_failure.dart';
import '../domain/workspace_entry.dart';

/// Folders that are large, generated or internal. They are not listed, so a
/// project with `node_modules` still opens quickly.
const hiddenFolders = {'.git', 'node_modules', '__pycache__', '.venv'};

/// Lists [base] as project-relative entries, skipping links and
/// [hiddenFolders] without descending into them.
Future<List<WorkspaceEntry>> walkProject(String base, int maxEntries) async {
  final entries = <WorkspaceEntry>[];
  Future<void> visit(Directory dir, String prefix) async {
    await for (final item in dir.list(followLinks: false)) {
      if (item is Link) continue;
      final name = p.basename(item.path);
      final isDirectory = item is Directory;
      if (isDirectory && hiddenFolders.contains(name)) continue;
      if (entries.length >= maxEntries) {
        throw AppFailure('This project has over $maxEntries entries.');
      }
      final path = prefix.isEmpty ? name : '$prefix/$name';
      entries.add(WorkspaceEntry(path: path, isDirectory: isDirectory));
      if (isDirectory) await visit(item, path);
    }
  }

  await visit(Directory(base), '');
  return entries;
}

Future<void> deleteEntry(String path) async {
  final type = await FileSystemEntity.type(path, followLinks: false);
  switch (type) {
    case FileSystemEntityType.directory:
      await Directory(path).delete(recursive: true);
    case FileSystemEntityType.notFound:
      throw AppFailure('"${p.basename(path)}" no longer exists.');
    default:
      await File(path).delete();
  }
}

/// Copies [source] to [target] without overwriting.
Future<void> copyNew(String source, String target) async {
  if (await FileSystemEntity.type(target, followLinks: false) !=
      FileSystemEntityType.notFound) {
    throw AppFailure('"${p.basename(target)}" already exists.');
  }
  await File(source).copy(target);
}
