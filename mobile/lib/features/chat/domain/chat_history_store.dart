import 'chat_message.dart';

/// Keeps the conversation between app launches. Attachments are not kept.
abstract interface class ChatHistoryStore {
  Future<List<ChatMessage>> load();

  Future<void> save(List<ChatMessage> messages);
}
