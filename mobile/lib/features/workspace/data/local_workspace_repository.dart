import 'dart:io';

import 'package:path/path.dart' as p;

import '../../../core/domain/app_failure.dart';
import '../domain/entry_name.dart';
import '../domain/workspace_entry.dart';
import '../domain/workspace_repository.dart';
import 'entry_ops.dart';
import 'text_file_io.dart';
import 'workspace_paths.dart';

class LocalWorkspaceRepository implements WorkspaceRepository {
  LocalWorkspaceRepository(
    Future<Directory> Function() rootProvider, {
    this.maxEntries = 2000,
  }) : _paths = WorkspacePaths(rootProvider);

  final WorkspacePaths _paths;
  final int maxEntries;

  @override
  Future<List<String>> listProjects() => guardFiles(() async {
    final names = [
      await for (final item in (await _paths.root()).list(followLinks: false))
        if (item is Directory) p.basename(item.path),
    ];
    return names..sort();
  });

  @override
  Future<void> createProject(String name) => guardFiles(() async {
    final path = await _paths.project(name);
    await _requireFree(path);
    await Directory(path).create();
  });

  @override
  Future<List<WorkspaceEntry>> listEntries(String project) =>
      guardFiles(() async {
        return walkProject(await _paths.project(project), maxEntries);
      });

  @override
  Future<void> delete(String project, String path) => guardFiles(() async {
    if (path.isEmpty) throw const AppFailure('Cannot delete the project.');
    return deleteEntry(await _paths.resolve(project, path));
  });

  @override
  Future<String> importFile(String project, String parent, String sourcePath) =>
      guardFiles(() async {
        final relative = _child(parent, p.basename(sourcePath));
        await copyNew(sourcePath, await _paths.resolve(project, relative));
        return relative;
      });

  @override
  Future<String> absolutePath(String project, String path) =>
      guardFiles(() => _paths.resolve(project, path));

  @override
  Future<String> createFile(String project, String parent, String name) =>
      guardFiles(() async {
        final relative = _child(parent, name);
        final path = await _paths.resolve(project, relative);
        await _requireFree(path);
        await File(path).create(exclusive: true);
        return relative;
      });

  @override
  Future<String> createDirectory(String project, String parent, String name) =>
      guardFiles(() async {
        final relative = _child(parent, name);
        final path = await _paths.resolve(project, relative);
        await _requireFree(path);
        await Directory(path).create();
        return relative;
      });

  @override
  Future<String> rename(String project, String path, String newName) =>
      guardFiles(() async {
        final source = await _paths.resolve(project, path);
        final entry = WorkspaceEntry(path: path, isDirectory: false);
        final relative = _child(entry.parent, newName);
        if (path.isEmpty || relative == path) return path;
        final target = await _paths.resolve(project, relative);
        await _requireFree(target, renamingFrom: source);
        final type = await FileSystemEntity.type(source);
        type == FileSystemEntityType.directory
            ? await Directory(source).rename(target)
            : await File(source).rename(target);
        return relative;
      });

  @override
  Future<String> readFile(String project, String path) => guardFiles(
    () async => readTextFile(File(await _paths.resolve(project, path))),
  );

  @override
  Future<void> writeFile(String project, String path, String content) =>
      guardFiles(
        () async =>
            writeTextFile(File(await _paths.resolve(project, path)), content),
      );

  String _child(String parent, String name) {
    final safe = validateEntryName(name);
    return parent.isEmpty ? safe : '$parent/$safe';
  }

  /// `rename` silently overwrites, so occupancy is checked first. A
  /// case-only rename on a case-insensitive disk is allowed.
  Future<void> _requireFree(String path, {String? renamingFrom}) async {
    final type = await FileSystemEntity.type(path, followLinks: false);
    if (type == FileSystemEntityType.notFound) return;
    if (renamingFrom != null &&
        renamingFrom.toLowerCase() == path.toLowerCase() &&
        await FileSystemEntity.identical(renamingFrom, path)) {
      return;
    }
    throw AppFailure('"${p.basename(path)}" already exists.');
  }
}
