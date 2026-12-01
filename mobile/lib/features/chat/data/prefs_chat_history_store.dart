import 'dart:convert';

import 'package:shared_preferences/shared_preferences.dart';

import '../domain/chat_history.dart';
import '../domain/chat_history_store.dart';
import '../domain/chat_message.dart';

class PrefsChatHistoryStore implements ChatHistoryStore {
  PrefsChatHistoryStore({
    SharedPreferencesAsync? preferences,
    this.policy = const ChatHistoryPolicy(),
  }) : _preferences = preferences ?? SharedPreferencesAsync();

  static const _key = 'chatHistory';

  final SharedPreferencesAsync _preferences;

  /// The same caps as the in-memory conversation, so storage stays bounded.
  final ChatHistoryPolicy policy;

  @override
  Future<List<ChatMessage>> load() async {
    final raw = await _preferences.getString(_key);
    if (raw == null) return const [];
    try {
      final items = jsonDecode(raw) as List<dynamic>;
      final messages = [
        for (final (index, item) in items.indexed)
          ChatMessage(
            id: index,
            role: (item as Map)['role'] == 'user'
                ? ChatRole.user
                : ChatRole.assistant,
            text: item['text'] as String,
          ),
      ];
      return messages.isEmpty ? messages : policy.apply(messages);
    } catch (_) {
      return const []; // A corrupt entry starts a fresh conversation.
    }
  }

  @override
  Future<void> save(List<ChatMessage> messages) {
    final kept = messages.isEmpty ? messages : policy.apply(messages);
    return _preferences.setString(
      _key,
      jsonEncode([
        for (final m in kept) {'role': m.role.name, 'text': m.text},
      ]),
    );
  }
}
