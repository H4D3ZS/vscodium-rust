import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/domain/app_failure.dart';
import '../domain/catalog_entries.dart';
import '../domain/model_catalog.dart';
import 'local_ai_providers.dart';

/// The models the user added: from a Hugging Face repo and file, or by link.
/// They are kept between launches until removed.
class CustomModelsNotifier extends Notifier<List<CatalogModel>> {
  @override
  List<CatalogModel> build() {
    Future.microtask(_load);
    return const [];
  }

  Future<void> _load() async {
    final saved = await ref.read(customModelStoreProvider).load();
    if (saved.isNotEmpty && state.isEmpty) state = saved;
  }

  Future<void> addFromHub(String repo, String file) =>
      _add(ref.read(modelResolverProvider).fromHub(repo, file));

  Future<void> addFromUrl(String url, {String? sha256}) =>
      _add(ref.read(modelResolverProvider).fromUrl(url, sha256: sha256));

  Future<void> _add(Future<CatalogModel> resolving) async {
    final model = await resolving;
    final taken = [
      ...builtInCatalog(),
      ...state,
    ].any((m) => m.file == model.file);
    if (taken) throw AppFailure('"${model.file}" is already in the list.');
    await _set([...state, model]);
  }

  /// Records the hash computed from an unverified download.
  Future<void> recordHash(String file, String sha256) => _set([
    for (final m in state)
      m.file == file && m.sha256 == null ? m.copyWith(localSha256: sha256) : m,
  ]);

  Future<void> remove(String file) => _set([
    for (final m in state)
      if (m.file != file) m,
  ]);

  Future<void> _set(List<CatalogModel> models) async {
    state = models;
    await ref.read(customModelStoreProvider).save(models);
  }
}
