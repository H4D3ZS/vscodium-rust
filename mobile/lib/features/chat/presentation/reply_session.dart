import 'dart:async';

import '../../../core/domain/app_failure.dart';

/// Consumes one reply stream. Fragments are batched so the markdown is not
/// re-laid out for every token.
class ReplySession {
  ReplySession({
    required this.onText,
    required this.onFinished,
    this.flushInterval = const Duration(milliseconds: 60),
    this.maxChars = 200000,
  });

  /// Receives the whole reply so far.
  final void Function(String text) onText;

  /// Called once, unless [cancel] came first. A null error means success.
  final void Function(Object? error) onFinished;
  final Duration flushInterval;
  final int maxChars;

  final _text = StringBuffer();
  StreamSubscription<String>? _subscription;
  Timer? _flushTimer;
  bool _closed = false;

  /// [open] runs only if the session survives [prepare], so stopping during
  /// preparation never reaches the backend.
  Future<void> start<T>(
    Future<T> Function() prepare,
    Stream<String> Function(T prepared) open,
  ) async {
    try {
      final prepared = await prepare();
      if (_closed) return;
      _subscription = open(prepared).listen(
        _add,
        onError: (Object error) => _finish(error),
        onDone: () => _finish(null),
        cancelOnError: true,
      );
    } catch (error) {
      _finish(error);
    }
  }

  void _add(String fragment) {
    _text.write(fragment);
    if (_text.length > maxChars) {
      return _finish(const AppFailure('The reply was too long and was cut.'));
    }
    _flushTimer ??= Timer(flushInterval, flush);
  }

  void flush() {
    _flushTimer?.cancel();
    _flushTimer = null;
    if (!_closed && _text.isNotEmpty) onText(_text.toString());
  }

  void _finish(Object? error) {
    if (_closed) return;
    flush();
    cancel();
    onFinished(error);
  }

  /// Aborts the request. No callback runs afterwards.
  void cancel() {
    _closed = true;
    _flushTimer?.cancel();
    _flushTimer = null;
    _subscription?.cancel();
    _subscription = null;
  }
}
