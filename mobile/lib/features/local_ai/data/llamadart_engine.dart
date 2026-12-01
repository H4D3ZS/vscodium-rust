import 'dart:async';

import 'package:llamadart/llamadart.dart';

import '../../../core/domain/app_failure.dart';
import '../../chat/domain/chat_message.dart';
import '../domain/local_engine.dart';

/// llama.cpp through the `llamadart` package. llamadart runs the model on its
/// own background isolate, so token generation never blocks the UI thread.
/// Prompts are rendered with the chat template embedded in the GGUF file.
class LlamadartEngine implements LocalEngine {
  LlamaEngine? _engine;
  String? _path;
  String? _projector;

  @override
  String? get loadedPath => _path;

  @override
  String? get loadedProjector => _projector;

  @override
  Future<void> load(
    String modelPath, {
    String? projectorPath,
    int contextSize = 4096,
  }) async {
    await unload();
    try {
      _engine = await LlamaEngine.load(
        LlamaModel(
          ModelSource.path(modelPath),
          projector: projectorPath == null
              ? null
              : ModelSource.path(projectorPath),
        ),
        params: ModelParams(contextSize: contextSize),
      );
      _path = modelPath;
      _projector = projectorPath;
    } catch (error) {
      throw AppFailure('Could not load the model: $error');
    }
  }

  @override
  Stream<String> generate(
    List<ChatMessage> messages,
    double temperature, {
    bool thinking = false,
  }) {
    final engine = _engine;
    if (engine == null) {
      return Stream.error(const AppFailure('No model is loaded.'));
    }
    return engine
        .create(
          [for (final message in messages) _turn(message)],
          params: GenerationParams(
            temp: temperature,
            // Thinking spends tokens before the answer starts.
            maxTokens: thinking ? 4096 : 1024,
          ),
          enableThinking: thinking,
        )
        .map((chunk) => chunk.choices.first.delta.content ?? '')
        .where((text) => text.isNotEmpty);
  }

  LlamaChatMessage _turn(ChatMessage message) {
    final role = message.role == ChatRole.user
        ? LlamaChatRole.user
        : LlamaChatRole.assistant;
    final image = message.imagePath;
    if (image == null || _projector == null) {
      return LlamaChatMessage.fromText(role: role, text: message.promptText);
    }
    return LlamaChatMessage.withContent(
      role: role,
      content: [
        LlamaImageContent(path: image),
        LlamaTextContent(message.promptText),
      ],
    );
  }

  @override
  Future<void> unload() async {
    final engine = _engine;
    _engine = null;
    _path = null;
    _projector = null;
    await engine?.dispose();
  }
}
