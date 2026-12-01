import 'dart:async';

import 'package:vscodium_mobile/core/domain/endpoint.dart';
import 'package:vscodium_mobile/features/chat/domain/chat_backend.dart';
import 'package:vscodium_mobile/features/settings/domain/app_settings.dart';
import 'package:vscodium_mobile/features/settings/domain/settings_repository.dart';

/// A [ChatBackend] whose replies are driven by the test.
class FakeChatBackend implements ChatBackend {
  final requests = <ChatRequest>[];
  final endpoints = <Endpoint>[];
  late StreamController<String> reply;
  int cancelCount = 0;
  List<String> models = ['local-model'];

  @override
  Stream<String> streamChat(ChatRequest request, Endpoint endpoint) {
    requests.add(request);
    endpoints.add(endpoint);
    reply = StreamController<String>(onCancel: () => cancelCount++);
    return reply.stream;
  }

  @override
  Future<List<String>> listModels(Endpoint endpoint) async => models;
}

class FakeTokenRepository implements TokenRepository {
  FakeTokenRepository([this.token]);

  String? token;

  @override
  Future<String?> read() async => token;

  @override
  Future<void> write(String? value) async => token = value;
}

class FakeSettingsRepository implements SettingsRepository {
  AppSettings saved = const AppSettings();

  @override
  Future<AppSettings> load() async => saved;

  @override
  Future<void> save(AppSettings settings) async => saved = settings;
}
