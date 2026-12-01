import 'package:vscodium_mobile/features/workspace/domain/workspace_entry.dart';
import 'package:vscodium_mobile/features/workspace/domain/workspace_repository.dart';

/// In memory, because real file IO does not complete inside widget tests.
class FakeWorkspaceRepository implements WorkspaceRepository {
  final files = <String, String>{'main.rs': 'fn main() {\n    run();\n}\n'};

  @override
  Future<List<String>> listProjects() async => ['demo'];

  @override
  Future<List<WorkspaceEntry>> listEntries(String project) async => [
    for (final path in files.keys)
      WorkspaceEntry(path: path, isDirectory: false),
  ];

  @override
  Future<String> readFile(String project, String path) async => files[path]!;

  @override
  Future<void> writeFile(String project, String path, String content) async =>
      files[path] = content;

  @override
  Future<void> delete(String project, String path) async =>
      files.removeWhere((key, _) => key == path || key.startsWith('$path/'));

  @override
  Future<String> importFile(String project, String parent, String source) =>
      throw UnimplementedError();

  @override
  Future<String> absolutePath(String project, String path) async =>
      '/fake/$project/$path';

  @override
  Future<String> createFile(String project, String parent, String name) async {
    files[name] = '';
    return name;
  }

  @override
  Future<String> createDirectory(String project, String parent, String name) =>
      throw UnimplementedError();

  @override
  Future<void> createProject(String name) => throw UnimplementedError();

  @override
  Future<String> rename(String project, String path, String newName) async {
    files[newName] = files.remove(path)!;
    return newName;
  }
}
