import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:vscodium_mobile/core/domain/endpoint.dart';
import 'package:vscodium_mobile/features/chat/data/openai_compatible_backend.dart';

import '../fakes/backend_harness.dart';
import '../fakes/raw_server.dart';

void main() {
  final harness = BackendHarness()..register();

  test('cancel closes the socket before any response headers', () async {
    harness.server = await RawServer.start();
    final subscription = harness.chat().listen((_) {});
    await harness.server!.request;
    await subscription.cancel();
    await harness.server!.disconnected.timeout(const Duration(seconds: 3));
  });

  test('cancel closes the socket while the stream is idle', () async {
    harness.server = await RawServer.start(
      response: sseResponse([chunk('first')]),
      close: false,
    );
    final first = Completer<String>();
    final subscription = harness.chat().listen(first.complete);
    expect(await first.future, 'first');
    await subscription.cancel();
    await harness.server!.disconnected.timeout(const Duration(seconds: 3));
  });

  test('lists models', () async {
    harness.server = await RawServer.start(
      response: jsonResponse('200 OK', '{"data":[{"id":"a"},{"id":"b"}]}'),
    );
    expect(
      await harness.backend.listModels(Endpoint.parse(harness.server!.url)),
      ['a', 'b'],
    );
    expect(await harness.server!.request, startsWith('GET /v1/models'));
  });

  test('listModels times out and closes the socket', () async {
    harness.server = await RawServer.start();
    harness.backend = OpenAiCompatibleBackend(
      harness.client,
      listTimeout: const Duration(milliseconds: 200),
    );
    await expectLater(
      harness.backend.listModels(Endpoint.parse(harness.server!.url)),
      failure('Timed out'),
    );
    await harness.server!.disconnected.timeout(const Duration(seconds: 3));
  });
}
