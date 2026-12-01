import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:vscodium_mobile/features/workspace/data/local_workspace_repository.dart';

/// A repository over a throwaway directory, holding one project: `demo`.
class WorkspaceHarness {
  late Directory temp;
  late LocalWorkspaceRepository repo;

  void register() {
    setUp(() async {
      temp = await Directory.systemTemp.createTemp('workspace_test');
      repo = open();
      await repo.createProject('demo');
    });
    tearDown(() => temp.delete(recursive: true));
  }

  LocalWorkspaceRepository open({int maxEntries = 2000}) =>
      LocalWorkspaceRepository(
        () async => Directory('${temp.path}/projects'),
        maxEntries: maxEntries,
      );

  Future<List<String>> paths() async =>
      (await repo.listEntries('demo')).map((e) => e.path).toList()..sort();
}
