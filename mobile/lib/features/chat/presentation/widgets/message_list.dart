import 'package:material_ui/material_ui.dart';

import '../../domain/chat_message.dart';
import 'message_bubble.dart';

class MessageList extends StatelessWidget {
  const MessageList({
    required this.messages,
    required this.isStreaming,
    super.key,
  });

  final List<ChatMessage> messages;
  final bool isStreaming;

  @override
  Widget build(BuildContext context) {
    if (messages.isEmpty) {
      return const Center(
        child: Padding(
          padding: EdgeInsets.all(32),
          child: Text(
            'Chat with a model on your own hardware.\n'
            'Set the endpoint in Settings to begin.',
            textAlign: TextAlign.center,
          ),
        ),
      );
    }
    // Reversed, so the view stays pinned to the newest text as it grows.
    return ListView.builder(
      reverse: true,
      padding: const EdgeInsets.all(12),
      itemCount: messages.length,
      itemBuilder: (context, index) {
        final message = messages[messages.length - 1 - index];
        return MessageBubble(
          key: ValueKey(message.id),
          message: message,
          isPending: isStreaming && index == 0 && message.text.isEmpty,
        );
      },
    );
  }
}
