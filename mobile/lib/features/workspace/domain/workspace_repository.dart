import 'workspace_entry.dart';

/// Local project folders. Paths are project-relative and `/`-separated.
/// Failures surface as `AppFailure`.
abstract interface class WorkspaceRepository {
  Future<List<String>> listProjects();

  Future<void> createProject(String name);

  Future<List<WorkspaceEntry>> listEntries(String project);

  /// Creates an empty file in [parent] (`''` is the root); returns its path.
  Future<String> createFile(String project, String parent, String name);

  Future<String> createDirectory(String project, String parent, String name);

  /// Renames within the same folder and never overwrites. Returns the new path.
  Future<String> rename(String project, String path, String newName);

  /// Deletes a file or a folder with everything in it.
  Future<void> delete(String project, String path);

  /// Copies the file at [sourcePath] into [parent] without overwriting;
  /// returns the new project-relative path.
  Future<String> importFile(String project, String parent, String sourcePath);

  /// The path on disk, for sharing a file out of the app.
  Future<String> absolutePath(String project, String path);

  Future<String> readFile(String project, String path);

  Future<void> writeFile(String project, String path, String content);
}
