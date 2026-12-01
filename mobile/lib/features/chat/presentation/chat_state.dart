import '../domain/chat_message.dart';
import '../domain/context_attachment.dart';

class ChatState {
  const ChatState({
    this.messages = const [],
    this.isStreaming = false,
    this.error,
    this.attachment,
  });

  final List<ChatMessage> messages;
  final bool isStreaming;
  final String? error;

  /// A file waiting to go out with the next message.
  final ContextAttachment? attachment;

  /// [error] and [attachment] are nullable, so they take a getter to allow
  /// clearing: `attachment: () => null`.
  ChatState copyWith({
    List<ChatMessage>? messages,
    bool? isStreaming,
    String? Function()? error,
    ContextAttachment? Function()? attachment,
  }) => ChatState(
    messages: messages ?? this.messages,
    isStreaming: isStreaming ?? this.isStreaming,
    error: error == null ? this.error : error(),
    attachment: attachment == null ? this.attachment : attachment(),
  );
}
