import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:vscodium_mobile/core/domain/endpoint.dart';

import '../fakes/backend_harness.dart';
import '../fakes/raw_server.dart';

void main() {
  final harness = BackendHarness()..register();

  test('streams deltas and sends a well-formed request', () async {
    harness.server = await RawServer.start(
      response: sseResponse([chunk('Hel'), chunk('lo'), '[DONE]']),
    );
    expect(await harness.chat(token: 'secret').toList(), ['Hel', 'lo']);
    final sent = await harness.server!.request;
    expect(sent, startsWith('POST /v1/chat/completions'));
    expect(sent.toLowerCase(), contains('authorization: bearer secret'));
    expect(jsonDecode(sent.split('\r\n\r\n')[1]), {
      'messages': [
        {'role': 'user', 'content': 'one\n\ntwo'},
      ],
      'temperature': 0.5,
      'stream': true,
    });
  });

  test('sends no Authorization header without a token', () async {
    harness.server = await RawServer.start(response: sseResponse(['[DONE]']));
    await harness.chat().toList();
    expect(
      (await harness.server!.request).toLowerCase(),
      isNot(contains('authoriz')),
    );
  });

  test('accepts finish_reason when [DONE] is missing', () async {
    final end = jsonEncode({
      'choices': [
        {'delta': <String, String>{}, 'finish_reason': 'stop'},
      ],
    });
    harness.server = await RawServer.start(
      response: sseResponse([chunk('ok'), end]),
    );
    expect(await harness.chat().toList(), ['ok']);
  });

  test('reports a truncated stream', () async {
    harness.server = await RawServer.start(
      response: sseResponse([chunk('half')]),
    );
    await expectLater(
      harness.chat(),
      emitsInOrder(['half', emitsError(anything)]),
    );
  });

  test('reports in-stream errors and HTTP errors', () async {
    harness.server = await RawServer.start(
      response: sseResponse(['{"error":{"message":"out of memory"}}']),
    );
    await expectLater(harness.chat().toList(), failure('out of memory'));
    await harness.server!.stop();
    harness.server = await RawServer.start(
      response: jsonResponse('404 Not Found', '{"error":"no such model"}'),
    );
    await expectLater(harness.chat().toList(), failure('no such model'));
  });

  test('explains an unreachable server', () async {
    final gone = await RawServer.start();
    final url = gone.url;
    await gone.stop();
    await expectLater(
      harness.backend.listModels(Endpoint.parse(url)),
      failure('127.0.0.1'),
    );
  });
}
