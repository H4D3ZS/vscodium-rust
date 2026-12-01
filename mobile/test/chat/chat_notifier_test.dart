import 'package:flutter_test/flutter_test.dart';
import 'package:vscodium_mobile/core/domain/app_failure.dart';
import 'package:vscodium_mobile/features/chat/domain/chat_history.dart';
import 'package:vscodium_mobile/features/chat/domain/chat_message.dart';
import 'package:vscodium_mobile/features/chat/domain/context_attachment.dart';

import '../fakes/chat_harness.dart';

void main() {
  final harness = ChatHarness();

  test('streams a reply into the last message', () async {
    harness.start();
    expect(harness.chat.send('  hi  '), isTrue);
    expect(harness.state.isStreaming, isTrue);
    await settle();
    expect(harness.backend.endpoints.single.token, 'tok');
    expect(harness.backend.requests.single.model, 'm');
    expect(harness.backend.requests.single.temperature, 0.2);
    expect(harness.backend.requests.single.messages.single.text, 'hi');
    harness.backend.reply
      ..add('Hel')
      ..add('lo');
    await settle();
    expect(harness.state.messages.last.text, 'Hello');
    await harness.backend.reply.close();
    await settle();
    expect(harness.state.isStreaming, isFalse);
    expect(harness.state.error, isNull);
  });

  test('refuses blank input and a second send while streaming', () async {
    harness.start();
    expect(harness.chat.send('   '), isFalse);
    harness.chat.send('a');
    expect(harness.chat.send('b'), isFalse);
  });

  test('a stream error is shown and the empty reply removed', () async {
    harness.start();
    harness.chat.send('hi');
    await settle();
    harness.backend.reply.addError(const AppFailure('boom'));
    await settle();
    expect(harness.state.error, 'boom');
    expect(harness.state.isStreaming, isFalse);
    expect(harness.state.messages.single.role, ChatRole.user);
    expect(harness.backend.cancelCount, 1);
  });

  test('an empty reply is reported', () async {
    harness.start();
    harness.chat.send('hi');
    await settle();
    await harness.backend.reply.close();
    await settle();
    expect(harness.state.error, contains('empty reply'));
  });

  test('a missing endpoint fails without calling the backend', () async {
    harness.start(url: '');
    harness.chat.send('hi');
    await settle();
    expect(harness.state.error, contains('Settings'));
    expect(harness.backend.requests, isEmpty);
  });

  test('an attached file goes out once with the question', () async {
    harness.start();
    harness.chat.attach(
      ContextAttachment.capped(name: 'main.rs', content: 'fn main() {}'),
    );
    expect(harness.chat.send('explain'), isTrue);
    await settle();
    final prompt = harness.backend.requests.single.messages.single.promptText;
    expect(prompt, allOf(contains('main.rs'), contains('fn main() {}')));
    expect(prompt, endsWith('explain'));
    expect(harness.state.attachment, isNull);
  });

  test('history stays within the cap', () async {
    harness.start(policy: const ChatHistoryPolicy(maxMessages: 4));
    for (var turn = 0; turn < 6; turn++) {
      harness.chat.send('q$turn');
      await settle();
      harness.backend.reply.add('a$turn');
      await harness.backend.reply.close();
      await settle();
    }
    expect(harness.state.messages.map((m) => m.text), ['q4', 'a4', 'q5', 'a5']);
    expect(harness.backend.requests.last.messages.length, lessThanOrEqualTo(4));
  });
}
