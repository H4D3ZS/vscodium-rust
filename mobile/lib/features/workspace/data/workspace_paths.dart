import 'dart:io';

import 'package:path/path.dart' as p;

import '../../../core/domain/app_failure.dart';
import '../domain/entry_name.dart';

/// Maps project-relative paths to disk and refuses to leave the project.
class WorkspacePaths {
  WorkspacePaths(this._rootProvider);

  final Future<Directory> Function() _rootProvider;

  Future<Directory> root() async =>
      (await _rootProvider()).create(recursive: true);

  Future<String> project(String name) async =>
      p.join((await root()).path, validateEntryName(name));

  Future<String> resolve(String projectName, String relative) async {
    final base = await project(projectName);
    if (relative.isEmpty) return base;
    final segments = relative.split('/');
    for (final segment in segments) {
      if (validateEntryName(segment) != segment) {
        throw AppFailure('Invalid path: "$relative"');
      }
    }
    final full = p.joinAll([base, ...segments]);
    await _rejectLinks(base, full);
    return full;
  }

  /// A symlink could point anywhere, so no part of a path may be one.
  Future<void> _rejectLinks(String base, String full) async {
    for (var path = full; p.isWithin(base, path); path = p.dirname(path)) {
      if (await FileSystemEntity.isLink(path)) {
        throw const AppFailure('Symbolic links are not supported.');
      }
    }
  }
}
