import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:vscodium_mobile/core/domain/app_failure.dart';
import 'package:vscodium_mobile/core/domain/endpoint.dart';
import 'package:vscodium_mobile/features/chat/data/routing_chat_backend.dart';
import 'package:vscodium_mobile/features/chat/domain/chat_backend.dart';
import 'package:vscodium_mobile/features/chat/domain/chat_message.dart';
import 'package:vscodium_mobile/features/local_ai/data/llama_chat_backend.dart';
import 'package:vscodium_mobile/features/local_ai/domain/local_engine.dart';
import 'package:vscodium_mobile/features/local_ai/domain/inference_config.dart';

class FakeEngine implements LocalEngine {
  final loads = <String>[];
  final prompts = <List<ChatMessage>>[];
  double? temperature;
  bool cancelled = false;

  @override
  String? loadedPath;

  @override
  String? loadedProjector;
  final contexts = <int>[];
  bool? thinking;

  @override
  Future<void> load(
    String modelPath, {
    String? projectorPath,
    int contextSize = 4096,
  }) async {
    loads.add(modelPath);
    loadedPath = modelPath;
    loadedProjector = projectorPath;
    contexts.add(contextSize);
  }

  @override
  Stream<String> generate(
    List<ChatMessage> messages,
    double temperature, {
    bool thinking = false,
  }) {
    prompts.add(messages);
    this.thinking = thinking;
    this.temperature = temperature;
    late StreamController<String> controller;
    controller = StreamController<String>(
      onListen: () {
        controller.add('Hel');
        controller.add('lo');
      },
      onCancel: () => cancelled = true,
    );
    return controller.stream;
  }

  @override
  Future<void> unload() async => loadedPath = null;
}

ChatRequest request(
  String model, {
  bool onDevice = true,
  bool thinking = false,
}) => ChatRequest(
  messages: const [ChatMessage(id: 0, role: ChatRole.user, text: 'hi')],
  model: model,
  temperature: 0.3,
  onDevice: onDevice,
  thinking: thinking,
);

void main() {
  late FakeEngine engine;
  late LlamaChatBackend backend;

  setUp(() {
    engine = FakeEngine();
    backend = LlamaChatBackend(
      engine,
      (file) async => file == 'm.gguf' ? '/models/m.gguf' : null,
    );
  });

  test('loads the model once and streams fragments', () async {
    final first = await backend
        .streamChat(request('m.gguf'), Endpoint.none)
        .take(2)
        .toList();
    expect(first, ['Hel', 'lo']);
    await backend.streamChat(request('m.gguf'), Endpoint.none).first;
    expect(engine.loads, ['/models/m.gguf']);
    expect(engine.temperature, 0.3);
    expect(engine.prompts.first.single.text, 'hi');
  });

  test('cancelling the stream stops generation', () async {
    await backend.streamChat(request('m.gguf'), Endpoint.none).first;
    expect(engine.cancelled, isTrue);
  });

  test('asks for a model when none is selected or downloaded', () async {
    await expectLater(
      backend.streamChat(request(''), Endpoint.none).toList(),
      throwsA(isA<AppFailure>()),
    );
    await expectLater(
      backend.streamChat(request('gone.gguf'), Endpoint.none).toList(),
      throwsA(
        isA<AppFailure>().having(
          (e) => e.message,
          'message',
          contains('not downloaded'),
        ),
      ),
    );
    expect(engine.loads, isEmpty);
  });

  test('switching models reloads the engine', () async {
    final other = LlamaChatBackend(engine, (file) async => '/models/$file');
    await other.streamChat(request('a.gguf'), Endpoint.none).first;
    await other.streamChat(request('b.gguf'), Endpoint.none).first;
    expect(engine.loads, ['/models/a.gguf', '/models/b.gguf']);
  });

  test('the router picks the backend by request', () async {
    final remote = LlamaChatBackend(FakeEngine(), (_) async => '/remote');
    final router = RoutingChatBackend(remote: remote, local: backend);
    await router.streamChat(request('m.gguf'), Endpoint.none).first;
    expect(engine.loads, ['/models/m.gguf']);
    await router.streamChat(request('x', onDevice: false), Endpoint.none).first;
    expect(engine.loads, hasLength(1));
  });

  test(
    'passes thinking, projector and a RAM-based context to the engine',
    () async {
      final withVision = LlamaChatBackend(
        engine,
        (file) async => '/models/$file',
        projector: (_) async => '/models/proj.gguf',
        ram: _Ram(4 * 1024 * 1024 * 1024),
      );
      await withVision
          .streamChat(request('m.gguf', thinking: true), Endpoint.none)
          .first;
      expect(engine.thinking, isTrue);
      expect(engine.loadedProjector, '/models/proj.gguf');
      expect(engine.contexts.single, 4096);
      await LlamaChatBackend(
        FakeEngine(),
        (file) async => '/models/$file',
        ram: _Ram(12 * 1000 * 1000 * 1000),
      ).streamChat(request('m.gguf'), Endpoint.none).first;
      expect(contextSizeFor(12 * 1000 * 1000 * 1000), 8192);
      expect(contextSizeFor(null), 4096);
      expect(engine.thinking, isTrue);
    },
  );

  test('thinking is off unless asked for', () async {
    await backend.streamChat(request('m.gguf'), Endpoint.none).first;
    expect(engine.thinking, isFalse);
  });
}

class _Ram implements DeviceRam {
  _Ram(this.bytes);

  final int bytes;

  @override
  Future<int?> totalBytes() async => bytes;
}
