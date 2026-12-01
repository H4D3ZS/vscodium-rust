import 'dart:convert';

import '../../../core/domain/app_failure.dart';

/// Collects a non-streaming response body, refusing anything over [maxBytes].
Future<String> readBody(
  Stream<List<int>> stream, {
  int maxBytes = 1 << 20,
}) async {
  final bytes = <int>[];
  await for (final chunk in stream) {
    bytes.addAll(chunk);
    if (bytes.length > maxBytes) {
      throw const AppFailure('The server response is too large.');
    }
  }
  return utf8.decode(bytes, allowMalformed: true);
}
