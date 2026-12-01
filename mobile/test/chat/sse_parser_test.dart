import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:vscodium_mobile/core/domain/app_failure.dart';
import 'package:vscodium_mobile/features/chat/data/sse_parser.dart';

Future<List<String>> parse(List<List<int>> chunks) =>
    parseSseData(Stream.fromIterable(chunks)).toList();

Future<List<String>> parseText(String text) => parse([utf8.encode(text)]);

void main() {
  test('emits one string per event', () async {
    expect(await parseText('data: {"a":1}\n\ndata: [DONE]\n\n'), [
      '{"a":1}',
      '[DONE]',
    ]);
  });

  test('survives splits at every byte, including inside UTF-8', () async {
    final bytes = utf8.encode('data: héllo ✓ 🚀\r\n\r\ndata: two\r\n\r\n');
    for (var split = 1; split < bytes.length; split++) {
      expect(await parse([bytes.sublist(0, split), bytes.sublist(split)]), [
        'héllo ✓ 🚀',
        'two',
      ], reason: 'split at $split');
    }
    expect(
      await parse([
        for (final b in bytes) [b],
      ]),
      ['héllo ✓ 🚀', 'two'],
    );
  });

  test('ignores comments and other fields; space is optional', () async {
    expect(await parseText(': ping\n\nevent: x\nid: 1\ndata:no-space\n\n\n'), [
      'no-space',
    ]);
  });

  test('joins multi-line data and flushes an unterminated event', () async {
    expect(await parseText('data: a\ndata: b\n\ndata: tail'), ['a\nb', 'tail']);
  });

  test('rejects an oversized event', () async {
    final line = 'data: ${'x' * 600000}\n';
    await expectLater(parseText('$line$line'), throwsA(isA<AppFailure>()));
  });

  test('cancelling reaches the source while it is silent', () async {
    final cancelled = Completer<void>();
    final source = StreamController<List<int>>(onCancel: cancelled.complete);
    final subscription = parseSseData(source.stream).listen((_) {});
    await subscription.cancel();
    await cancelled.future.timeout(const Duration(seconds: 1));
    await source.close();
  });
}
