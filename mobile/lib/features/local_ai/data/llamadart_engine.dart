import 'dart:async';

import 'package:llamadart/llamadart.dart';

import '../../../core/domain/app_failure.dart';
import '../../chat/domain/chat_message.dart';
import '../domain/local_engine.dart';

/// llama.cpp through the `llamadart` package. llamadart runs the model on its
/// own background isolate, so token generation never blocks the UI thread.
class LlamadartEngine implements LocalEngine {
  LlamadartEngine({this.contextSize = 4096});

  final int contextSize;
  LlamaEngine? _engine;
  String? _path;

  @override
  String? get loadedPath => _path;

  @override
  Future<void> load(String modelPath) async {
    await unload();
    try {
      _engine = await LlamaEngine.load(
        LlamaModel(ModelSource.path(modelPath)),
        params: ModelParams(contextSize: contextSize),
      );
      _path = modelPath;
    } catch (error) {
      throw AppFailure('Could not load the model: $error');
    }
  }

  @override
  Stream<String> generate(List<ChatMessage> messages, double temperature) {
    final engine = _engine;
    if (engine == null) {
      return Stream.error(const AppFailure('No model is loaded.'));
    }
    final turns = [
      for (final m in messages)
        LlamaChatMessage.fromText(
          role: m.role == ChatRole.user
              ? LlamaChatRole.user
              : LlamaChatRole.assistant,
          text: m.promptText,
        ),
    ];
    return engine
        .create(
          turns,
          params: GenerationParams(temp: temperature, maxTokens: 1024),
          enableThinking: false,
        )
        .map((chunk) => chunk.choices.first.delta.content ?? '')
        .where((text) => text.isNotEmpty);
  }

  @override
  Future<void> unload() async {
    final engine = _engine;
    _engine = null;
    _path = null;
    await engine?.dispose();
  }
}
