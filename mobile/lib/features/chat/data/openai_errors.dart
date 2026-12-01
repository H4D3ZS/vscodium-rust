import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;

import '../../../core/domain/app_failure.dart';
import '../../../core/domain/endpoint.dart';

const _maxDetailChars = 300;

String errorDetail(Object? error) {
  final message = error is Map ? error['message'] : null;
  final text = (message ?? error).toString();
  return text.length > _maxDetailChars
      ? '${text.substring(0, _maxDetailChars)}…'
      : text;
}

AppFailure httpStatusFailure(int status, String body) {
  if (status == 401 || status == 403) {
    return AppFailure('HTTP $status: check the bearer token in Settings.');
  }
  if (status >= 300 && status < 400) {
    return AppFailure(
      'HTTP $status: the server redirected. Enter its final URL.',
    );
  }
  var detail = body.trim();
  try {
    final json = jsonDecode(detail);
    if (json is Map && json['error'] != null) {
      detail = errorDetail(json['error']);
    }
  } on FormatException {
    // Not JSON: show the raw body.
  }
  return AppFailure('HTTP $status ${errorDetail(detail)}'.trim());
}

AppFailure transportFailure(Object error, Endpoint endpoint) {
  if (error is AppFailure) return error;
  final where = '${endpoint.baseUrl.host}:${endpoint.baseUrl.port}';
  if (error is TimeoutException) {
    return AppFailure('Timed out waiting for $where.');
  }
  if (error is FormatException) {
    return const AppFailure('The server sent text that is not valid UTF-8.');
  }
  if (error is http.ClientException) {
    return AppFailure(
      'Network error talking to $where. Check the address, that this device is '
      'on the same network, and that the server listens on the LAN rather than '
      'only on 127.0.0.1. (${error.message})',
    );
  }
  return AppFailure('Request to $where failed: $error');
}
