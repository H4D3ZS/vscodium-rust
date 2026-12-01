import '../../../core/domain/endpoint.dart';
import '../domain/chat_backend.dart';

/// Sends each request to the on-device or the remote backend.
class RoutingChatBackend implements ChatBackend {
  const RoutingChatBackend({required this.remote, required this.local});

  final ChatBackend remote;
  final ChatBackend local;

  @override
  Stream<String> streamChat(ChatRequest request, Endpoint endpoint) =>
      (request.onDevice ? local : remote).streamChat(request, endpoint);

  @override
  Future<List<String>> listModels(Endpoint endpoint) =>
      remote.listModels(endpoint);
}
