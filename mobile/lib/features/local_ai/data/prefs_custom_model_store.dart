import 'package:shared_preferences/shared_preferences.dart';

import '../domain/custom_model_store.dart';
import '../domain/model_catalog.dart';

class PrefsCustomModelStore implements CustomModelStore {
  PrefsCustomModelStore([SharedPreferencesAsync? preferences])
    : _preferences = preferences ?? SharedPreferencesAsync();

  static const _key = 'customModels';

  final SharedPreferencesAsync _preferences;

  @override
  Future<List<CatalogModel>> load() async {
    final raw = await _preferences.getString(_key);
    if (raw == null) return const [];
    try {
      return decodeCustomModels(raw);
    } catch (_) {
      return const []; // Corrupt data starts an empty list.
    }
  }

  @override
  Future<void> save(List<CatalogModel> models) =>
      _preferences.setString(_key, encodeCustomModels(models));
}
