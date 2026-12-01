import 'package:material_ui/material_ui.dart';

import '../../domain/chat_message.dart';
import 'markdown_view.dart';

class MessageBubble extends StatelessWidget {
  const MessageBubble({
    required this.message,
    required this.isPending,
    super.key,
  });

  final ChatMessage message;
  final bool isPending;

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final isUser = message.role == ChatRole.user;
    final file = message.attachment;
    return Align(
      alignment: isUser ? Alignment.centerRight : Alignment.centerLeft,
      child: Container(
        margin: const EdgeInsets.symmetric(vertical: 6),
        padding: const EdgeInsets.all(12),
        decoration: BoxDecoration(
          color: isUser ? colors.primaryContainer : colors.surfaceContainerHigh,
          borderRadius: BorderRadius.circular(12),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (file != null)
              Chip(
                avatar: const Icon(Icons.description_outlined, size: 18),
                label: Text(file.label, overflow: TextOverflow.ellipsis),
              ),
            if (isPending)
              const _WaitingIndicator()
            else if (isUser)
              SelectableText(message.text)
            else
              MarkdownView(message.text),
          ],
        ),
      ),
    );
  }
}

class _WaitingIndicator extends StatelessWidget {
  const _WaitingIndicator();

  @override
  Widget build(BuildContext context) => const Row(
    mainAxisSize: MainAxisSize.min,
    children: [
      SizedBox.square(
        dimension: 16,
        child: CircularProgressIndicator(strokeWidth: 2),
      ),
      SizedBox(width: 10),
      Text('Waiting for the model…'),
    ],
  );
}
