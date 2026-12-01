import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:vscodium_mobile/app.dart';
import 'package:vscodium_mobile/features/chat/presentation/chat_providers.dart';
import 'package:vscodium_mobile/features/settings/domain/app_settings.dart';
import 'package:vscodium_mobile/features/settings/presentation/settings_providers.dart';
import 'package:vscodium_mobile/features/workspace/presentation/workspace_providers.dart';

import 'fake_chat_backend.dart';
import 'fake_workspace_repository.dart';

/// The real app with only its outside world replaced.
class TestApp {
  final backend = FakeChatBackend();
  final tokens = FakeTokenRepository('stored-token');
  final settings = FakeSettingsRepository();
  final workspace = FakeWorkspaceRepository();

  Future<void> pump(
    WidgetTester tester, {
    ThemePreference theme = ThemePreference.dark,
  }) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      ProviderScope(
        retry: (_, _) => null,
        overrides: [
          chatBackendProvider.overrideWithValue(backend),
          tokenRepositoryProvider.overrideWithValue(tokens),
          settingsRepositoryProvider.overrideWithValue(settings),
          workspaceRepositoryProvider.overrideWithValue(workspace),
          initialSettingsProvider.overrideWithValue(
            AppSettings(baseUrl: '192.168.1.5:1536', theme: theme),
          ),
        ],
        child: const VscodiumMobileApp(),
      ),
    );
  }
}
