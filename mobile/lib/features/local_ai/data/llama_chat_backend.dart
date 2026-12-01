import '../../../core/domain/app_failure.dart';
import '../../../core/domain/endpoint.dart';
import '../../chat/domain/chat_backend.dart';
import '../domain/local_engine.dart';

/// Resolves a downloaded model's file name to its path, or null if absent.
typedef ModelPathResolver = Future<String?> Function(String fileName);

/// Adapts a [LocalEngine] to the chat interface. `ChatRequest.model` is the
/// model's file name; the endpoint is ignored.
class LlamaChatBackend implements ChatBackend {
  LlamaChatBackend(this._engine, this._resolve);

  final LocalEngine _engine;
  final ModelPathResolver _resolve;

  @override
  Stream<String> streamChat(ChatRequest request, Endpoint endpoint) async* {
    if (request.model.isEmpty) {
      throw const AppFailure('Pick a downloaded model in Settings first.');
    }
    final path = await _resolve(request.model);
    if (path == null) {
      throw AppFailure('"${request.model}" is not downloaded.');
    }
    if (_engine.loadedPath != path) await _engine.load(path);
    // Cancelling this stream cancels the engine's, which stops generation.
    yield* _engine.generate(request.messages, request.temperature);
  }

  @override
  Future<List<String>> listModels(Endpoint endpoint) async => const [];
}
