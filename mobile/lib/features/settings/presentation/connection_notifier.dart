import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/domain/app_failure.dart';
import '../../chat/presentation/chat_providers.dart';
import 'settings_providers.dart';

sealed class ConnectionStatus {
  const ConnectionStatus();
}

class ConnectionUntested extends ConnectionStatus {
  const ConnectionUntested();
}

class ConnectionTesting extends ConnectionStatus {
  const ConnectionTesting();
}

class ConnectionOk extends ConnectionStatus {
  const ConnectionOk(this.models);

  final List<String> models;
}

class ConnectionFailed extends ConnectionStatus {
  const ConnectionFailed(this.message);

  final String message;
}

/// Tests the saved endpoint by listing its models.
class ConnectionNotifier extends Notifier<ConnectionStatus> {
  int _attempt = 0;

  @override
  ConnectionStatus build() => const ConnectionUntested();

  void reset() {
    _attempt++;
    state = const ConnectionUntested();
  }

  Future<void> test() async {
    final attempt = ++_attempt;
    state = const ConnectionTesting();
    ConnectionStatus result;
    try {
      final endpoint = await ref.read(endpointProvider)();
      final backend = ref.read(chatBackendProvider);
      result = ConnectionOk(await backend.listModels(endpoint));
    } catch (error) {
      result = ConnectionFailed(describeError(error));
    }
    // A newer test or an edited URL makes this result stale.
    if (ref.mounted && attempt == _attempt) state = result;
  }
}

final connectionProvider =
    NotifierProvider<ConnectionNotifier, ConnectionStatus>(
      ConnectionNotifier.new,
    );
