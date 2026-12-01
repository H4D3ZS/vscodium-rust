import 'package:flutter_test/flutter_test.dart';
import 'package:vscodium_mobile/features/workspace/domain/file_tree.dart';
import 'package:vscodium_mobile/features/workspace/domain/workspace_entry.dart';

void main() {
  const entries = [
    WorkspaceEntry(path: 'z.txt', isDirectory: false),
    WorkspaceEntry(path: 'src/b.rs', isDirectory: false),
    WorkspaceEntry(path: 'src', isDirectory: true),
    WorkspaceEntry(path: 'A.md', isDirectory: false),
  ];

  List<String> rows(Set<String> expanded) =>
      visibleTree(entries, expanded).map((e) => e.path).toList();

  test('folders come first and collapsed children are hidden', () {
    expect(rows({}), ['src', 'A.md', 'z.txt']);
    expect(rows({'src'}), ['src', 'src/b.rs', 'A.md', 'z.txt']);
  });
}
