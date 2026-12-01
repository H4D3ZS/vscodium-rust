import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:vscodium_mobile/core/domain/app_failure.dart';
import 'package:vscodium_mobile/core/domain/endpoint.dart';
import 'package:vscodium_mobile/features/chat/data/routing_chat_backend.dart';
import 'package:vscodium_mobile/features/chat/domain/chat_backend.dart';
import 'package:vscodium_mobile/features/chat/domain/chat_message.dart';
import 'package:vscodium_mobile/features/local_ai/data/llama_chat_backend.dart';
import 'package:vscodium_mobile/features/local_ai/domain/local_engine.dart';
import 'package:vscodium_mobile/features/local_ai/domain/model_catalog.dart';

class FakeEngine implements LocalEngine {
  final loads = <String>[];
  final prompts = <List<ChatMessage>>[];
  double? temperature;
  bool cancelled = false;

  @override
  String? loadedPath;

  @override
  Future<void> load(String modelPath) async {
    loads.add(modelPath);
    loadedPath = modelPath;
  }

  @override
  Stream<String> generate(List<ChatMessage> messages, double temperature) {
    prompts.add(messages);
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

ChatRequest request(String model, {bool onDevice = true}) => ChatRequest(
  messages: const [ChatMessage(id: 0, role: ChatRole.user, text: 'hi')],
  model: model,
  temperature: 0.3,
  onDevice: onDevice,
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

  group('model fit', () {
    const gb = 1024 * 1024 * 1024;
    final small = modelCatalog.firstWhere((m) => m.file.contains('1.5b'));
    final big = modelCatalog.firstWhere((m) => m.file.contains('3b'));

    test('a 4 GB phone fits the 1.5B model and not the 3B one', () {
      expect(fitFor(small, 4 * gb), ModelFit.recommended);
      expect(fitFor(big, 4 * gb), ModelFit.tooLarge);
    });

    test('an 8 GB phone is fine with the 3B model', () {
      expect(fitFor(big, 8 * gb), ModelFit.recommended);
    });

    test('unknown memory is a warning, never a block', () {
      expect(fitFor(big, null), ModelFit.tight);
    });

    test('catalog entries are Q4 GGUF files on Hugging Face', () {
      for (final model in modelCatalog) {
        expect(model.file.toLowerCase(), contains('q4_k_m'));
        expect(model.file, endsWith('.gguf'));
        expect(model.sha256, hasLength(64));
        expect(model.url.host, 'huggingface.co');
        expect(model.bytes, lessThan(2.5 * gb));
      }
    });
  });
}
