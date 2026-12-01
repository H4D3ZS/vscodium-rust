import 'dart:convert';

import 'package:http/http.dart' as http;

import '../../../core/domain/app_failure.dart';
import '../domain/model_catalog.dart';

final _repoPattern = RegExp(r'^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$');
final _hashPattern = RegExp(r'^[0-9a-fA-F]{64}$');

/// Turns what the user typed into a [CatalogModel] with a real size and, for
/// Hugging Face, sha256. Nothing is downloaded here.
class ModelResolver {
  ModelResolver(this._client, {Uri? hub, this.allowHttp = false})
    : _hub = hub ?? Uri.https('huggingface.co');

  final http.Client _client;
  final Uri _hub;

  /// Accept http:// links. Only tests against a loopback server set this.
  final bool allowHttp;

  /// Reads size and sha256 from `/api/models/<repo>/tree/main`.
  Future<CatalogModel> fromHub(
    String repo,
    String file, {
    String? title,
  }) async {
    final name = file.trim();
    final id = repo.trim();
    if (!_repoPattern.hasMatch(id)) {
      throw const AppFailure('Enter a repo like "owner/name".');
    }
    if (!name.toLowerCase().endsWith('.gguf') || name.contains('..')) {
      throw const AppFailure('The file must be a .gguf file.');
    }
    final slash = name.lastIndexOf('/');
    final dir = slash < 0 ? '' : '/${name.substring(0, slash)}';
    final tree = _hub.replace(path: '/api/models/$id/tree/main$dir');
    final response = await _client.get(tree);
    if (response.statusCode != 200) {
      throw AppFailure('Hugging Face answered HTTP ${response.statusCode}.');
    }
    final entries = jsonDecode(response.body) as List<dynamic>;
    for (final entry in entries.cast<Map<String, dynamic>>()) {
      if (entry['path'] != name) continue;
      final hash = (entry['lfs'] as Map<String, dynamic>?)?['oid'] as String?;
      final size = entry['size'] as int?;
      if (hash == null || size == null) {
        throw const AppFailure('That file has no size or checksum on the Hub.');
      }
      return CatalogModel(
        title: title ?? name.split('/').last,
        file: name.split('/').last,
        repo: id,
        bytes: size,
        sha256: hash,
        directUrl: slash < 0 ? null : _hubUrl(id, name),
        supportsThinking: true,
        custom: true,
      );
    }
    throw AppFailure('"$name" is not in $id.');
  }

  Uri _hubUrl(String repo, String file) =>
      _hub.replace(path: '/$repo/resolve/main/$file');

  /// Sizes the file with a HEAD request. [sha256] is optional; without it the
  /// model is shown as unverified and hashed after the download.
  Future<CatalogModel> fromUrl(String address, {String? sha256}) async {
    final uri = Uri.tryParse(address.trim());
    if (uri == null ||
        (uri.scheme != 'https' && !(allowHttp && uri.scheme == 'http')) ||
        uri.host.isEmpty) {
      throw const AppFailure('Enter a direct https:// link to a .gguf file.');
    }
    final name = uri.pathSegments.isEmpty ? '' : uri.pathSegments.last;
    if (!name.toLowerCase().endsWith('.gguf')) {
      throw const AppFailure('The link must end in a .gguf file name.');
    }
    final hash = sha256?.trim() ?? '';
    if (hash.isNotEmpty && !_hashPattern.hasMatch(hash)) {
      throw const AppFailure('A sha256 is 64 hexadecimal characters.');
    }
    final response = await _client.head(uri);
    if (response.statusCode != 200) {
      throw AppFailure('The server answered HTTP ${response.statusCode}.');
    }
    // `Response.contentLength` is 0 for HEAD, so read the header itself.
    final size = int.tryParse(response.headers['content-length'] ?? '');
    if (size == null || size <= 0) {
      throw const AppFailure('The server did not report the file size.');
    }
    return CatalogModel(
      title: name,
      file: name,
      bytes: size,
      sha256: hash.isEmpty ? null : hash.toLowerCase(),
      directUrl: uri,
      supportsThinking: true,
      custom: true,
    );
  }
}
