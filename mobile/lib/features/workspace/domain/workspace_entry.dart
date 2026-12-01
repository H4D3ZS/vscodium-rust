class WorkspaceEntry {
  const WorkspaceEntry({required this.path, required this.isDirectory});

  /// Relative to the project root, always separated by `/`.
  final String path;
  final bool isDirectory;

  String get name => path.substring(path.lastIndexOf('/') + 1);

  String get parent {
    final slash = path.lastIndexOf('/');
    return slash < 0 ? '' : path.substring(0, slash);
  }

  int get depth => '/'.allMatches(path).length;
}

/// Identifies one file inside a project. A record, so it compares by value.
typedef FileRef = ({String project, String path});
