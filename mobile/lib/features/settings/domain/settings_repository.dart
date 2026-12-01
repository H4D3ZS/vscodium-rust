import 'app_settings.dart';

abstract interface class SettingsRepository {
  Future<AppSettings> load();

  Future<void> save(AppSettings settings);
}

/// Secret storage, kept apart from ordinary preferences.
abstract interface class TokenRepository {
  Future<String?> read();

  /// A null or blank [token] deletes the stored one.
  Future<void> write(String? token);
}
