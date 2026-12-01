import 'dart:io';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:http/http.dart' as http;
import 'package:http/io_client.dart';

import '../../local_ai/data/llama_chat_backend.dart';
import '../../local_ai/domain/catalog_entries.dart';
import '../../local_ai/presentation/local_ai_providers.dart';
import '../data/openai_compatible_backend.dart';
import '../data/prefs_chat_history_store.dart';
import '../data/routing_chat_backend.dart';
import '../domain/chat_backend.dart';
import '../domain/chat_history.dart';
import '../domain/chat_history_store.dart';
import 'chat_notifier.dart';
import 'chat_state.dart';

final httpClientProvider = Provider<http.Client>((ref) {
  // Without this an unreachable LAN address hangs for over a minute.
  final client = IOClient(
    HttpClient()..connectionTimeout = const Duration(seconds: 10),
  );
  ref.onDispose(client.close);
  return client;
});

final chatBackendProvider = Provider<ChatBackend>(
  (ref) => RoutingChatBackend(
    remote: OpenAiCompatibleBackend(ref.watch(httpClientProvider)),
    local: LlamaChatBackend(
      ref.watch(localEngineProvider),
      (file) => ref.read(modelStoreProvider).pathOf(file),
      projector: (file) async {
        final name = projectorFileFor(file);
        return name == null ? null : ref.read(modelStoreProvider).pathOf(name);
      },
      ram: ref.watch(deviceRamProvider),
    ),
  ),
);

final chatHistoryPolicyProvider = Provider<ChatHistoryPolicy>(
  (ref) => const ChatHistoryPolicy(),
);

/// Auto-disposed: when nothing shows the chat, its HTTP stream is cancelled.
final chatProvider = NotifierProvider.autoDispose<ChatNotifier, ChatState>(
  ChatNotifier.new,
);

final chatHistoryStoreProvider = Provider<ChatHistoryStore>(
  (ref) => PrefsChatHistoryStore(policy: ref.watch(chatHistoryPolicyProvider)),
);
