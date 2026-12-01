import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;

import '../../../core/domain/app_failure.dart';
import '../../../core/domain/endpoint.dart';
import '../domain/chat_backend.dart';
import 'chat_payload.dart';
import 'chat_stream_call.dart';
import 'openai_errors.dart';
import 'response_body.dart';

/// Works with any `/v1/chat/completions` server. The caller owns [_client].
class OpenAiCompatibleBackend implements ChatBackend {
  OpenAiCompatibleBackend(
    this._client, {
    this.idleTimeout = const Duration(minutes: 5),
    this.listTimeout = const Duration(seconds: 10),
  });

  final http.Client _client;

  /// Long, because a local model may spend minutes on prompt processing.
  final Duration idleTimeout;
  final Duration listTimeout;

  @override
  Stream<String> streamChat(ChatRequest request, Endpoint endpoint) =>
      ChatStreamCall(
        client: _client,
        endpoint: endpoint,
        idleTimeout: idleTimeout,
        buildRequest: (abort) =>
            _request('POST', endpoint, 'chat/completions', abort)
              ..body = jsonEncode(chatPayload(request)),
      ).stream;

  @override
  Future<List<String>> listModels(Endpoint endpoint) async {
    final abort = Completer<void>();
    try {
      return await _fetchModels(endpoint, abort.future).timeout(listTimeout);
    } catch (error) {
      throw transportFailure(error, endpoint);
    } finally {
      abort.complete();
    }
  }

  Future<List<String>> _fetchModels(
    Endpoint endpoint,
    Future<void> abort,
  ) async {
    final response = await _client.send(
      _request('GET', endpoint, 'models', abort),
    );
    final body = await readBody(response.stream);
    if (response.statusCode != 200) {
      throw httpStatusFailure(response.statusCode, body);
    }
    return parseModelList(body);
  }

  /// Redirects are off so the bearer token only reaches the configured URL.
  http.AbortableRequest _request(
    String method,
    Endpoint endpoint,
    String route,
    Future<void> abort,
  ) {
    final request = http.AbortableRequest(
      method,
      endpoint.resolve(route),
      abortTrigger: abort,
    )..followRedirects = false;
    request.headers['Content-Type'] = 'application/json';
    final token = endpoint.token;
    if (token != null) {
      if (token.contains(RegExp(r'[^\x21-\x7e]'))) {
        throw const AppFailure('The bearer token has invalid characters.');
      }
      request.headers['Authorization'] = 'Bearer $token';
    }
    return request;
  }
}
