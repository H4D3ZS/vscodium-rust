import '../../../core/domain/endpoint.dart';
import 'chat_message.dart';

class ChatRequest {
  const ChatRequest({
    required this.messages,
    required this.model,
    required this.temperature,
    this.onDevice = false,
    this.thinking = false,
  });

  final List<ChatMessage> messages;

  /// Empty lets the server use whichever model it has loaded.
  final String model;
  final double temperature;

  /// Answer with the on-device model; `model` is then its file name.
  final bool onDevice;

  /// On-device only: let a thinking model reason before it answers.
  final bool thinking;
}

/// A chat model server. Failures surface as `AppFailure`.
abstract interface class ChatBackend {
  /// Emits reply fragments as they arrive. Cancelling the subscription must
  /// abort the underlying request.
  Stream<String> streamChat(ChatRequest request, Endpoint endpoint);

  Future<List<String>> listModels(Endpoint endpoint);
}
