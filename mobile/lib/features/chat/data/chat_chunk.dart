import 'dart:convert';

import '../../../core/domain/app_failure.dart';
import 'openai_errors.dart';

/// The parts of one streamed `chat.completion.chunk` that the app uses.
class ChatChunk {
  const ChatChunk({this.content = '', this.isFinal = false});

  factory ChatChunk.decode(String data) {
    final Object? json;
    try {
      json = jsonDecode(data);
    } on FormatException {
      throw const AppFailure('The server sent a malformed stream chunk.');
    }
    if (json is! Map) {
      throw const AppFailure('The server sent an unexpected stream chunk.');
    }
    if (json['error'] != null) {
      throw AppFailure('Server error: ${errorDetail(json['error'])}');
    }
    final choices = json['choices'];
    // Usage and keep-alive chunks carry no choices.
    if (choices is! List || choices.isEmpty) return const ChatChunk();
    final choice = choices.first;
    if (choice is! Map) return const ChatChunk();
    final delta = choice['delta'];
    final content = delta is Map ? delta['content'] : null;
    return ChatChunk(
      content: content is String ? content : '',
      isFinal: choice['finish_reason'] != null,
    );
  }

  final String content;
  final bool isFinal;
}
