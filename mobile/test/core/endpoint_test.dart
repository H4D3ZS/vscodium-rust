import 'package:flutter_test/flutter_test.dart';
import 'package:vscodium_mobile/core/domain/app_failure.dart';
import 'package:vscodium_mobile/core/domain/endpoint.dart';

void main() {
  test('normalizes scheme, trailing slash and /v1', () {
    for (final input in [
      '192.168.1.2:1536',
      ' http://192.168.1.2:1536/ ',
      'http://192.168.1.2:1536/v1/',
    ]) {
      expect(
        Endpoint.parse(input).resolve('models').toString(),
        'http://192.168.1.2:1536/v1/models',
      );
    }
  });

  test('keeps a reverse-proxy path prefix and blanks empty tokens', () {
    final endpoint = Endpoint.parse('https://box.local/llm/v1', token: '  ');
    expect(
      endpoint.resolve('chat/completions').path,
      '/llm/v1/chat/completions',
    );
    expect(endpoint.token, isNull);
  });

  test('rejects unusable input', () {
    for (final input in ['', 'ftp://h', 'http://', 'http://u:p@h', 'h/?a=1']) {
      expect(
        () => Endpoint.parse(input),
        throwsA(isA<AppFailure>()),
        reason: input,
      );
    }
  });
}
