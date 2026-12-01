import '../../../core/domain/endpoint.dart';
import 'chat_message.dart';

class ChatRequest {
  const ChatRequest({
    required this.messages,
    required this.model,
    required this.temperature,
  });

  final List<ChatMessage> messages;

  /// Empty lets the server use whichever model it has loaded.
  final String model;
  final double temperature;
}

/// A chat model server. Failures surface as `AppFailure`.
abstract interface class ChatBackend {
  /// Emits reply fragments as they arrive. Cancelling the subscription must
  /// abort the underlying request.
  Stream<String> streamChat(ChatRequest request, Endpoint endpoint);

  Future<List<String>> listModels(Endpoint endpoint);
}
