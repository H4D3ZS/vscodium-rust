import 'dart:io';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:http/http.dart' as http;
import 'package:http/io_client.dart';

import '../data/openai_compatible_backend.dart';
import '../domain/chat_backend.dart';
import '../domain/chat_history.dart';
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
  (ref) => OpenAiCompatibleBackend(ref.watch(httpClientProvider)),
);

final chatHistoryPolicyProvider = Provider<ChatHistoryPolicy>(
  (ref) => const ChatHistoryPolicy(),
);

/// Auto-disposed: when nothing shows the chat, its HTTP stream is cancelled.
final chatProvider = NotifierProvider.autoDispose<ChatNotifier, ChatState>(
  ChatNotifier.new,
);
