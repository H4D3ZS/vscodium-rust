import 'workspace_repository.dart';

typedef SearchHit = ({String path, int line, String text});

/// Finds [query] in every readable text file of [project]. Files that cannot
/// be read as text (binary, over 1 MB) are skipped. Stops after [maxHits].
Future<List<SearchHit>> searchProject(
  WorkspaceRepository repository,
  String project,
  String query, {
  bool caseSensitive = false,
  int maxHits = 200,
}) async {
  if (query.isEmpty) return const [];
  final needle = caseSensitive ? query : query.toLowerCase();
  final hits = <SearchHit>[];
  final entries = await repository.listEntries(project);
  final files = [
    for (final entry in entries)
      if (!entry.isDirectory) entry.path,
  ]..sort();
  for (final path in files) {
    final String text;
    try {
      text = await repository.readFile(project, path);
    } catch (_) {
      continue;
    }
    final lines = text.split('\n');
    for (var i = 0; i < lines.length; i++) {
      final haystack = caseSensitive ? lines[i] : lines[i].toLowerCase();
      if (!haystack.contains(needle)) continue;
      hits.add((path: path, line: i + 1, text: lines[i].trim()));
      if (hits.length >= maxHits) return hits;
    }
  }
  return hits;
}
