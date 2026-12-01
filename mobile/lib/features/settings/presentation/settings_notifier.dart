import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../domain/app_settings.dart';
import 'settings_providers.dart';

class SettingsNotifier extends Notifier<AppSettings> {
  @override
  AppSettings build() => ref.watch(initialSettingsProvider);

  /// Applies [next] at once, then persists it. Throws if saving fails.
  Future<void> update(AppSettings next) {
    state = next;
    return ref.read(settingsRepositoryProvider).save(next);
  }
}
