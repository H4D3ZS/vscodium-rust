import 'package:flutter_test/flutter_test.dart';
import 'package:vscodium_mobile/features/chat/domain/chat_message.dart';

import '../fakes/chat_harness.dart';

void main() {
  final harness = ChatHarness();

  test('stop cancels the stream and keeps partial text', () async {
    harness.start();
    harness.chat.send('hi');
    await settle();
    harness.backend.reply.add('partial');
    await Future<void>.delayed(Duration.zero);
    harness.chat.stop();
    expect(harness.backend.cancelCount, 1);
    expect(harness.state.isStreaming, isFalse);
    expect(harness.state.messages.last.text, 'partial');
    expect(harness.state.error, isNull);
  });

  test('stop before the request goes out never sends it', () async {
    harness.start();
    harness.chat.send('hi');
    harness.chat.stop();
    await settle();
    expect(harness.backend.requests, isEmpty);
    expect(harness.state.messages.single.role, ChatRole.user);
  });

  test('closing the screen cancels the HTTP stream', () async {
    harness.start();
    harness.chat.send('hi');
    await settle();
    harness.screen.close();
    await harness.container.pump();
    expect(harness.backend.cancelCount, 1);
  });

  test('clear cancels and empties the conversation', () async {
    harness.start();
    harness.chat.send('hi');
    await settle();
    harness.chat.clear();
    expect(harness.backend.cancelCount, 1);
    expect(harness.state.messages, isEmpty);
  });
}
