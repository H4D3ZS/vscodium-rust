import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/domain/app_failure.dart';
import '../../../core/domain/endpoint.dart';
import '../../settings/domain/app_settings.dart';
import '../../settings/presentation/settings_providers.dart';
import '../domain/chat_backend.dart';
import '../domain/chat_message.dart';
import '../domain/context_attachment.dart';
import 'chat_providers.dart';
import 'chat_state.dart';
import 'reply_session.dart';

class ChatNotifier extends Notifier<ChatState> {
  ReplySession? _session;
  int _nextId = 0;

  @override
  ChatState build() {
    ref.onDispose(() => _session?.cancel());
    _restore();
    return const ChatState();
  }

  /// Loads the saved conversation unless the user has already started one.
  Future<void> _restore() async {
    try {
      final saved = await ref.read(chatHistoryStoreProvider).load();
      if (saved.isEmpty || state.messages.isNotEmpty) return;
      _nextId = saved.length;
      state = state.copyWith(messages: saved);
    } catch (_) {
      // Unreadable history must not stop chat from working.
    }
  }

  void _persist() {
    if (state.isStreaming) return;
    Future(() => ref.read(chatHistoryStoreProvider).save(state.messages))
        .catchError((Object _) {});
  }

  void attach(ContextAttachment attachment) =>
      state = state.copyWith(attachment: () => attachment);

  void removeAttachment() => state = state.copyWith(attachment: () => null);

  void attachImage(String path) =>
      state = state.copyWith(imagePath: () => path);

  void removeImage() => state = state.copyWith(imagePath: () => null);

  /// Returns false if there is nothing to send or a reply is in progress.
  bool send(String input) {
    final text = input.trim();
    final file = state.attachment;
    final image = state.imagePath;
    if (state.isStreaming || (text.isEmpty && file == null && image == null)) {
      return false;
    }
    final question = ChatMessage(
      id: _nextId++,
      role: ChatRole.user,
      text: text,
      attachment: file,
      imagePath: image,
    );
    final reply = ChatMessage(
      id: _nextId++,
      role: ChatRole.assistant,
      text: '',
    );
    final policy = ref.read(chatHistoryPolicyProvider);
    final history = policy.apply([...state.messages, question]);
    state = ChatState(
      messages: policy.apply([...history, reply]),
      isStreaming: true,
    );
    _stream(history, reply.id);
    return true;
  }

  void _stream(List<ChatMessage> history, int replyId) {
    final settings = ref.read(settingsProvider);
    final onDevice = settings.mode == BackendMode.onDevice;
    final resolveEndpoint = onDevice
        ? () async => Endpoint.none
        : ref.read(endpointProvider);
    final backend = ref.read(chatBackendProvider);
    final request = ChatRequest(
      messages: history,
      model: onDevice ? settings.localModel : settings.model,
      temperature: settings.temperature,
      onDevice: onDevice,
      thinking: settings.thinkingModels.contains(settings.localModel),
    );
    final session = _session = ReplySession(
      onText: (text) => _setReply(replyId, text),
      onFinished: (error) => _finish(replyId, error),
    );
    session.start(
      resolveEndpoint,
      (endpoint) => backend.streamChat(request, endpoint),
    );
  }

  void _setReply(int id, String text) {
    state = state.copyWith(
      messages: List.unmodifiable([
        for (final message in state.messages)
          message.id == id ? message.withText(text) : message,
      ]),
    );
  }

  /// Aborts the request and keeps whatever text has arrived.
  void stop() {
    final session = _session;
    if (session == null) return;
    session.flush();
    session.cancel();
    _finish(state.messages.last.id, null, stopped: true);
  }

  void clear() {
    _session?.cancel();
    _session = null;
    state = ChatState(attachment: state.attachment);
    _persist();
  }

  void _finish(int replyId, Object? error, {bool stopped = false}) {
    _session = null;
    final isEmpty = state.messages.any(
      (m) => m.id == replyId && m.text.isEmpty,
    );
    final messages = [
      for (final message in state.messages)
        if (!(isEmpty && message.id == replyId)) message,
    ];
    var failure = error == null ? null : describeError(error);
    if (failure == null && isEmpty && !stopped) {
      failure = 'The model returned an empty reply.';
    }
    state = state.copyWith(
      messages: ref.read(chatHistoryPolicyProvider).apply(messages),
      isStreaming: false,
      error: () => failure,
    );
    _persist();
  }
}
