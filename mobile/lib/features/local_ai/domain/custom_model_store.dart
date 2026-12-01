import 'dart:convert';

import 'model_catalog.dart';

/// Keeps the models the user added themselves between launches.
abstract interface class CustomModelStore {
  Future<List<CatalogModel>> load();

  Future<void> save(List<CatalogModel> models);
}

String encodeCustomModels(List<CatalogModel> models) => jsonEncode([
  for (final m in models)
    {
      'title': m.title,
      'file': m.file,
      'repo': m.repo,
      'bytes': m.bytes,
      'sha256': m.sha256,
      'url': m.directUrl?.toString(),
      'localSha256': m.localSha256,
    },
]);

/// Skips entries that are malformed, so one bad row cannot hide the rest.
List<CatalogModel> decodeCustomModels(String raw) {
  final models = <CatalogModel>[];
  final items = jsonDecode(raw);
  if (items is! List) return models;
  for (final item in items) {
    try {
      final map = item as Map<String, dynamic>;
      final url = map['url'] as String?;
      models.add(
        CatalogModel(
          title: map['title'] as String,
          file: map['file'] as String,
          repo: map['repo'] as String? ?? '',
          bytes: map['bytes'] as int?,
          sha256: map['sha256'] as String?,
          directUrl: url == null ? null : Uri.parse(url),
          supportsThinking: true,
          custom: true,
          localSha256: map['localSha256'] as String?,
        ),
      );
    } catch (_) {
      continue;
    }
  }
  return models;
}
