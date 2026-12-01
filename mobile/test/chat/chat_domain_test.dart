import 'package:flutter_test/flutter_test.dart';
import 'package:vscodium_mobile/features/chat/domain/chat_history.dart';
import 'package:vscodium_mobile/features/chat/domain/chat_message.dart';
import 'package:vscodium_mobile/features/chat/domain/context_attachment.dart';

ChatMessage message(int id, ChatRole role, int size) =>
    ChatMessage(id: id, role: role, text: 'x' * size);

void main() {
  test('character cap drops old turns and orphaned replies', () {
    final kept = const ChatHistoryPolicy(maxChars: 25).apply([
      message(0, ChatRole.user, 10),
      message(1, ChatRole.assistant, 10),
      message(2, ChatRole.user, 10),
    ]);
    expect(kept.map((m) => m.id), [2]);
  });

  test('the newest message survives even when it alone is too big', () {
    final kept = const ChatHistoryPolicy(maxChars: 5)
        .apply([message(0, ChatRole.user, 100)]);
    expect(kept, hasLength(1));
  });

  test('attachments are truncated', () {
    final file = ContextAttachment.capped(
      name: 'a',
      content: 'abcdef',
      maxChars: 3,
    );
    expect(file.content, 'abc');
    expect(file.label, contains('truncated'));
  });

  test('the prompt fence outgrows backticks in the file', () {
    final file = ContextAttachment.capped(name: 'r.md', content: '```\nx\n```');
    expect(file.toPromptBlock(), 'r.md:\n````\n```\nx\n```\n````');
  });
}
