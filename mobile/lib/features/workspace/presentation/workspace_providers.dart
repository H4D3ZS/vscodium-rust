import 'dart:io';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';

import '../data/local_workspace_repository.dart';
import '../domain/workspace_entry.dart';
import '../domain/workspace_repository.dart';

final workspaceRepositoryProvider = Provider<WorkspaceRepository>(
  (ref) => LocalWorkspaceRepository(() async {
    final documents = await getApplicationDocumentsDirectory();
    return Directory(p.join(documents.path, 'projects'));
  }),
);

final projectsProvider = FutureProvider.autoDispose<List<String>>(
  (ref) => ref.watch(workspaceRepositoryProvider).listProjects(),
);

final entriesProvider = FutureProvider.autoDispose
    .family<List<WorkspaceEntry>, String>(
      (ref, project) =>
          ref.watch(workspaceRepositoryProvider).listEntries(project),
    );

class OpenProjectNotifier extends Notifier<String?> {
  @override
  String? build() => null;

  void open(String project) => state = project;

  void close() => state = null;
}

final openProjectProvider = NotifierProvider<OpenProjectNotifier, String?>(
  OpenProjectNotifier.new,
);
