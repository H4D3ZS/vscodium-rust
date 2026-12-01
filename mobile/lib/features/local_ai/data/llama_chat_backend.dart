import '../../../core/domain/app_failure.dart';
import '../../../core/domain/endpoint.dart';
import '../../chat/domain/chat_backend.dart';
import '../domain/inference_config.dart';
import '../domain/local_engine.dart';

/// Resolves a downloaded file's name to its path, or null if absent.
typedef ModelPathResolver = Future<String?> Function(String fileName);

/// The path of the vision projector installed for a model, or null.
typedef ProjectorResolver = Future<String?> Function(String modelFile);

/// Adapts a [LocalEngine] to the chat interface. `ChatRequest.model` is the
/// model's file name; the endpoint is ignored.
class LlamaChatBackend implements ChatBackend {
  LlamaChatBackend(this._engine, this._resolve, {this.projector, this.ram});

  final LocalEngine _engine;
  final ModelPathResolver _resolve;
  final ProjectorResolver? projector;
  final DeviceRam? ram;

  @override
  Stream<String> streamChat(ChatRequest request, Endpoint endpoint) async* {
    if (request.model.isEmpty) {
      throw const AppFailure('Pick a downloaded model in Settings first.');
    }
    final path = await _resolve(request.model);
    if (path == null) {
      throw AppFailure('"${request.model}" is not downloaded.');
    }
    final projectorPath = await projector?.call(request.model);
    if (_engine.loadedPath != path ||
        _engine.loadedProjector != projectorPath) {
      final context = contextSizeFor(await ram?.totalBytes());
      await _engine.load(
        path,
        projectorPath: projectorPath,
        contextSize: context,
      );
    }
    // Cancelling this stream cancels the engine's, which stops generation.
    yield* _engine.generate(
      request.messages,
      request.temperature,
      thinking: request.thinking,
    );
  }

  @override
  Future<List<String>> listModels(Endpoint endpoint) async => const [];
}
