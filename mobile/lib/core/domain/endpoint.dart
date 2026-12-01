import 'app_failure.dart';

/// A validated OpenAI-compatible server address plus an optional bearer token.
class Endpoint {
  const Endpoint._(this.baseUrl, this.token);

  /// Accepts `192.168.1.10:1536`, `http://host:1234/v1/` and the like.
  /// A trailing `/v1` is dropped because [resolve] adds it back.
  factory Endpoint.parse(String input, {String? token}) {
    var text = input.trim();
    if (text.isEmpty) {
      throw const AppFailure('Set the endpoint URL in Settings first.');
    }
    if (!text.contains('://')) text = 'http://$text';
    final uri = Uri.tryParse(text);
    if (uri == null ||
        (uri.scheme != 'http' && uri.scheme != 'https') ||
        uri.host.isEmpty ||
        uri.userInfo.isNotEmpty ||
        uri.hasQuery ||
        uri.hasFragment) {
      throw AppFailure('Invalid endpoint URL: "${input.trim()}"');
    }
    var path = uri.path.replaceAll(RegExp(r'/+$'), '');
    if (path.endsWith('/v1')) path = path.substring(0, path.length - 3);
    final secret = token?.trim();
    return Endpoint._(
      uri.replace(path: path),
      secret == null || secret.isEmpty ? null : secret,
    );
  }

  /// Stands in when no server is used, as with on-device chat.
  static final none = Endpoint._(Uri.parse('http://localhost'), null);

  final Uri baseUrl;
  final String? token;

  /// Returns the URL of an API [route] such as `models`.
  Uri resolve(String route) =>
      baseUrl.replace(path: '${baseUrl.path}/v1/$route');
}
