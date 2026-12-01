import 'chat_message.dart';

/// Bounds how much conversation is held in memory and resent to the model.
class ChatHistoryPolicy {
  const ChatHistoryPolicy({this.maxMessages = 100, this.maxChars = 400000});

  final int maxMessages;
  final int maxChars;

  /// Drops the oldest messages until both limits hold. The newest message is
  /// always kept, and the result never starts with an orphaned reply.
  List<ChatMessage> apply(List<ChatMessage> messages) {
    var start = messages.length;
    var chars = 0;
    while (start > 0 && messages.length - start < maxMessages) {
      final next = chars + messages[start - 1].sizeInChars;
      if (next > maxChars && start < messages.length) break;
      chars = next;
      start--;
    }
    while (start < messages.length - 1 &&
        messages[start].role == ChatRole.assistant) {
      start++;
    }
    return List.unmodifiable(messages.sublist(start));
  }
}
