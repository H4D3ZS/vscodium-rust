import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'app.dart';
import 'features/settings/data/prefs_settings_repository.dart';
import 'features/settings/domain/app_settings.dart';
import 'features/settings/presentation/settings_providers.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  final repository = PrefsSettingsRepository();
  var settings = const AppSettings();
  try {
    settings = await repository.load();
  } catch (error, stack) {
    // Unreadable preferences must not stop the app from starting.
    FlutterError.reportError(
      FlutterErrorDetails(exception: error, stack: stack),
    );
  }
  runApp(
    ProviderScope(
      // Failures are shown to the user instead of being silently retried.
      retry: (retryCount, error) => null,
      overrides: [
        settingsRepositoryProvider.overrideWithValue(repository),
        initialSettingsProvider.overrideWithValue(settings),
      ],
      child: const VscodiumMobileApp(),
    ),
  );
}
