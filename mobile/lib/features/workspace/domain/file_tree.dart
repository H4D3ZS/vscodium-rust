import 'workspace_entry.dart';

/// Orders entries as a tree (folders first, then by name) and hides the
/// children of folders that are not in [expanded].
List<WorkspaceEntry> visibleTree(
  List<WorkspaceEntry> entries,
  Set<String> expanded,
) {
  final children = <String, List<WorkspaceEntry>>{};
  for (final entry in entries) {
    children.putIfAbsent(entry.parent, () => []).add(entry);
  }
  final rows = <WorkspaceEntry>[];
  void visit(String parent) {
    final level = children[parent] ?? <WorkspaceEntry>[];
    level.sort(_compare);
    for (final entry in level) {
      rows.add(entry);
      if (entry.isDirectory && expanded.contains(entry.path)) visit(entry.path);
    }
  }

  visit('');
  return rows;
}

int _compare(WorkspaceEntry a, WorkspaceEntry b) {
  if (a.isDirectory != b.isDirectory) return a.isDirectory ? -1 : 1;
  return a.name.toLowerCase().compareTo(b.name.toLowerCase());
}
