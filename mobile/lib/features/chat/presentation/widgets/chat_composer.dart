import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../chat_providers.dart';

class ChatComposer extends ConsumerStatefulWidget {
  const ChatComposer({super.key});

  @override
  ConsumerState<ChatComposer> createState() => _ChatComposerState();
}

class _ChatComposerState extends ConsumerState<ChatComposer> {
  final _input = TextEditingController();

  @override
  void dispose() {
    _input.dispose();
    super.dispose();
  }

  void _send() {
    if (ref.read(chatProvider.notifier).send(_input.text)) _input.clear();
  }

  @override
  Widget build(BuildContext context) {
    final (isStreaming, attachment) = ref.watch(
      chatProvider.select((s) => (s.isStreaming, s.attachment)),
    );
    final chat = ref.read(chatProvider.notifier);
    return Padding(
      padding: const EdgeInsets.all(8),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (attachment != null)
            InputChip(
              avatar: const Icon(Icons.attach_file, size: 18),
              label: Text(attachment.label, overflow: TextOverflow.ellipsis),
              onDeleted: chat.removeAttachment,
            ),
          Row(
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              Expanded(
                child: TextField(
                  controller: _input,
                  minLines: 1,
                  maxLines: 5,
                  decoration: const InputDecoration(hintText: 'Message'),
                ),
              ),
              const SizedBox(width: 8),
              IconButton.filled(
                tooltip: isStreaming ? 'Stop' : 'Send',
                onPressed: isStreaming ? chat.stop : _send,
                icon: Icon(isStreaming ? Icons.stop : Icons.send),
              ),
            ],
          ),
        ],
      ),
    );
  }
}
