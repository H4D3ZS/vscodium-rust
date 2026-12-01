import 'dart:async';

import 'package:http/http.dart' as http;

import '../../../core/domain/app_failure.dart';
import '../../../core/domain/endpoint.dart';
import 'chat_chunk.dart';
import 'openai_errors.dart';
import 'response_body.dart';
import 'sse_parser.dart';

/// One streaming completion. It owns the socket: finishing, failing and
/// cancelling all end in [_release].
class ChatStreamCall {
  ChatStreamCall({
    required this.client,
    required this.endpoint,
    required this.buildRequest,
    required this.idleTimeout,
  });

  final http.Client client;
  final Endpoint endpoint;
  final http.BaseRequest Function(Future<void> abort) buildRequest;
  final Duration idleTimeout;

  final _abort = Completer<void>();
  late final StreamController<String> _output = StreamController<String>(
    onListen: _start,
    onPause: () => _events?.pause(),
    onResume: () => _events?.resume(),
    onCancel: _release,
  );
  StreamSubscription<String>? _events;
  bool _sawFinishReason = false;

  Stream<String> get stream => _output.stream;

  Future<void> _start() async {
    try {
      final response = await client
          .send(buildRequest(_abort.future))
          .timeout(idleTimeout);
      if (_abort.isCompleted) {
        // Cancelled as the headers landed: listen and cancel to free it.
        await response.stream.listen(null).cancel();
        return;
      }
      if (response.statusCode != 200) {
        final body = await readBody(response.stream.timeout(idleTimeout));
        return _fail(httpStatusFailure(response.statusCode, body));
      }
      _events = parseSseData(
        response.stream.timeout(idleTimeout),
      ).listen(_onData, onError: _fail, onDone: _onDone, cancelOnError: true);
    } catch (error) {
      _fail(error);
    }
  }

  void _onData(String data) {
    if (_abort.isCompleted) return;
    if (data.trim() == '[DONE]') return _succeed();
    try {
      final chunk = ChatChunk.decode(data);
      _sawFinishReason = _sawFinishReason || chunk.isFinal;
      if (chunk.content.isNotEmpty) _output.add(chunk.content);
    } on AppFailure catch (failure) {
      _fail(failure);
    }
  }

  void _onDone() {
    if (_sawFinishReason) return _succeed();
    _fail(
      const AppFailure(
        'The stream ended before the reply finished. Check that the endpoint '
        'is OpenAI-compatible.',
      ),
    );
  }

  void _succeed() {
    if (_abort.isCompleted) return;
    _release();
    _output.close();
  }

  void _fail(Object error) {
    if (_abort.isCompleted) return;
    _release();
    _output.addError(transportFailure(error, endpoint));
    _output.close();
  }

  /// Cancels the listener before aborting so no abort error reaches it.
  Future<void> _release() async {
    final cancelled = _events?.cancel();
    _events = null;
    if (!_abort.isCompleted) _abort.complete();
    await cancelled;
  }
}
