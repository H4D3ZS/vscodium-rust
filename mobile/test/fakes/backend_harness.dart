import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/io_client.dart';
import 'package:vscodium_mobile/core/domain/app_failure.dart';
import 'package:vscodium_mobile/core/domain/endpoint.dart';
import 'package:vscodium_mobile/features/chat/data/openai_compatible_backend.dart';
import 'package:vscodium_mobile/features/chat/domain/chat_backend.dart';
import 'package:vscodium_mobile/features/chat/domain/chat_message.dart';

import 'raw_server.dart';

const testRequest = ChatRequest(
  messages: [
    ChatMessage(id: 0, role: ChatRole.user, text: 'one'),
    ChatMessage(id: 1, role: ChatRole.user, text: 'two'),
  ],
  model: '',
  temperature: 0.5,
);

String chunk(String content) => jsonEncode({
  'choices': [
    {
      'delta': {'content': content},
    },
  ],
});

Matcher failure(String part) => throwsA(
  isA<AppFailure>().having((f) => f.message, 'message', contains(part)),
);

/// The real backend and HTTP client, pointed at a [RawServer].
class BackendHarness {
  late IOClient client;
  late OpenAiCompatibleBackend backend;
  RawServer? server;

  void register() {
    setUp(() {
      client = IOClient(HttpClient());
      backend = OpenAiCompatibleBackend(client);
    });
    tearDown(() async {
      client.close();
      await server?.stop();
      server = null;
    });
  }

  Stream<String> chat({String? token}) => backend.streamChat(
    testRequest,
    Endpoint.parse(server!.url, token: token),
  );
}
