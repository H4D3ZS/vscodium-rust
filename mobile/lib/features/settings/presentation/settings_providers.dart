import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/domain/endpoint.dart';
import '../data/prefs_settings_repository.dart';
import '../data/secure_token_repository.dart';
import '../domain/app_settings.dart';
import '../domain/settings_repository.dart';
import 'settings_notifier.dart';

final settingsRepositoryProvider = Provider<SettingsRepository>(
  (ref) => PrefsSettingsRepository(),
);

final tokenRepositoryProvider = Provider<TokenRepository>(
  (ref) => const SecureTokenRepository(),
);

/// Overridden in `main` with what was loaded before the first frame.
final initialSettingsProvider = Provider<AppSettings>(
  (ref) => const AppSettings(),
);

final settingsProvider = NotifierProvider<SettingsNotifier, AppSettings>(
  SettingsNotifier.new,
);

typedef EndpointResolver = Future<Endpoint> Function();

/// Builds the endpoint from the saved URL and the securely stored token.
final endpointProvider = Provider<EndpointResolver>(
  (ref) => () async {
    final baseUrl = ref.read(settingsProvider).baseUrl;
    final token = await ref.read(tokenRepositoryProvider).read();
    return Endpoint.parse(baseUrl, token: token);
  },
);
