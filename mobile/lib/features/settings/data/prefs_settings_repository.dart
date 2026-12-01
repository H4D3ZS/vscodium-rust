import 'package:shared_preferences/shared_preferences.dart';

import '../domain/app_settings.dart';
import '../domain/settings_repository.dart';

class PrefsSettingsRepository implements SettingsRepository {
  PrefsSettingsRepository([SharedPreferencesAsync? preferences])
    : _preferences = preferences ?? SharedPreferencesAsync();

  final SharedPreferencesAsync _preferences;

  @override
  Future<AppSettings> load() async {
    const defaults = AppSettings();
    final temperature = await _preferences.getDouble('temperature');
    final theme = await _preferences.getString('theme');
    final mode = await _preferences.getString('mode');
    return AppSettings(
      baseUrl: await _preferences.getString('baseUrl') ?? defaults.baseUrl,
      model: await _preferences.getString('model') ?? defaults.model,
      temperature: (temperature ?? defaults.temperature).clamp(
        0,
        AppSettings.maxTemperature,
      ),
      theme: ThemePreference.values.asNameMap()[theme] ?? defaults.theme,
      mode: BackendMode.values.asNameMap()[mode] ?? defaults.mode,
      localModel:
          await _preferences.getString('localModel') ?? defaults.localModel,
      thinkingModels: {...?await _preferences.getStringList('thinkingModels')},
    );
  }

  @override
  Future<void> save(AppSettings settings) async {
    await _preferences.setString('baseUrl', settings.baseUrl);
    await _preferences.setString('model', settings.model);
    await _preferences.setDouble('temperature', settings.temperature);
    await _preferences.setString('theme', settings.theme.name);
    await _preferences.setString('mode', settings.mode.name);
    await _preferences.setString('localModel', settings.localModel);
    await _preferences.setStringList(
      'thinkingModels',
      settings.thinkingModels.toList(),
    );
  }
}
