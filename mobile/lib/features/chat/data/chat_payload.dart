import 'dart:convert';

import '../../../core/domain/app_failure.dart';
import '../domain/chat_backend.dart';

/// The `/v1/chat/completions` request body.
Map<String, Object?> chatPayload(ChatRequest request) {
  final messages = <Map<String, String>>[];
  for (final message in request.messages) {
    final role = message.role.name;
    // A failed turn can leave two user messages in a row, which strict chat
    // templates reject, so neighbours with the same role are merged.
    if (messages.isNotEmpty && messages.last['role'] == role) {
      messages.last['content'] =
          '${messages.last['content']}\n\n${message.promptText}';
    } else {
      messages.add({'role': role, 'content': message.promptText});
    }
  }
  return {
    if (request.model.isNotEmpty) 'model': request.model,
    'messages': messages,
    'temperature': request.temperature,
    'stream': true,
  };
}

/// Reads model ids from a `GET /v1/models` response.
List<String> parseModelList(String body) {
  try {
    final json = jsonDecode(body);
    final data = json is Map ? json['data'] : null;
    if (data is List) {
      return [
        for (final item in data)
          if (item is Map && item['id'] is String) item['id'] as String,
      ];
    }
  } on FormatException {
    // Reported below.
  }
  throw const AppFailure('The server did not return an OpenAI model list.');
}
