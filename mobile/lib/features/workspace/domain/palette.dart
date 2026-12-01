class PaletteItem {
  const PaletteItem({required this.title, required this.run, this.subtitle});

  final String title;
  final String? subtitle;
  final void Function() run;
}

/// Items whose title contains [query]'s characters in order, best first:
/// a contiguous match beats a scattered one, and earlier beats later.
List<PaletteItem> filterPalette(List<PaletteItem> items, String query) {
  final needle = query.trim().toLowerCase();
  if (needle.isEmpty) return items;
  final scored = <(int, PaletteItem)>[];
  for (final item in items) {
    final score = _score(item.title.toLowerCase(), needle);
    if (score != null) scored.add((score, item));
  }
  scored.sort((a, b) => a.$1.compareTo(b.$1));
  return [for (final (_, item) in scored) item];
}

/// Lower is better; null means no match.
int? _score(String title, String needle) {
  final contiguous = title.indexOf(needle);
  if (contiguous >= 0) return contiguous;
  var at = 0;
  for (final char in needle.runes) {
    at = title.indexOf(String.fromCharCode(char), at);
    if (at < 0) return null;
    at++;
  }
  return 1000 + at;
}
