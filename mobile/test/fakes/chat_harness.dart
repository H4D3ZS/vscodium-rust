import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:vscodium_mobile/features/chat/domain/chat_history.dart';
import 'package:vscodium_mobile/features/chat/presentation/chat_notifier.dart';
import 'package:vscodium_mobile/features/chat/presentation/chat_providers.dart';
import 'package:vscodium_mobile/features/chat/presentation/chat_state.dart';
import 'package:vscodium_mobile/features/settings/domain/app_settings.dart';
import 'package:vscodium_mobile/features/settings/presentation/settings_providers.dart';

import 'fake_chat_backend.dart';

/// Long enough for the endpoint to resolve and a reply batch to flush.
Future<void> settle() =>
    Future<void>.delayed(const Duration(milliseconds: 100));

/// The real chat notifier wired to a [FakeChatBackend].
class ChatHarness {
  late FakeChatBackend backend;
  late ProviderContainer container;
  late ProviderSubscription<ChatState> screen;

  ChatNotifier get chat => container.read(chatProvider.notifier);
  ChatState get state => container.read(chatProvider);

  void start({String url = '192.168.1.5:1536', ChatHistoryPolicy? policy}) {
    backend = FakeChatBackend();
    container = ProviderContainer.test(
      overrides: [
        chatBackendProvider.overrideWithValue(backend),
        tokenRepositoryProvider.overrideWithValue(FakeTokenRepository('tok')),
        initialSettingsProvider.overrideWithValue(
          AppSettings(baseUrl: url, model: 'm', temperature: 0.2),
        ),
        if (policy != null) chatHistoryPolicyProvider.overrideWithValue(policy),
      ],
    );
    // Stands in for the chat screen, which keeps the provider alive.
    screen = container.listen(chatProvider, (_, _) {});
  }
}
