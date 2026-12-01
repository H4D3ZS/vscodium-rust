import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'chat_providers.dart';
import 'widgets/chat_composer.dart';
import 'widgets/error_banner.dart';
import 'widgets/message_list.dart';

class ChatScreen extends ConsumerWidget {
  const ChatScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final state = ref.watch(chatProvider);
    return Scaffold(
      appBar: AppBar(
        title: const Text('Chat'),
        actions: [
          IconButton(
            tooltip: 'Clear conversation',
            onPressed: state.messages.isEmpty
                ? null
                : ref.read(chatProvider.notifier).clear,
            icon: const Icon(Icons.delete_sweep_outlined),
          ),
        ],
      ),
      body: Column(
        children: [
          Expanded(
            child: MessageList(
              messages: state.messages,
              isStreaming: state.isStreaming,
            ),
          ),
          if (state.error != null) ErrorBanner(state.error!),
          const ChatComposer(),
        ],
      ),
    );
  }
}
