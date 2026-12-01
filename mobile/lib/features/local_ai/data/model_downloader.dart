import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:http/http.dart' as http;

import '../../../core/domain/app_failure.dart';

typedef DownloadProgress = ({int received, int total});

/// Downloads one file to `<target>.part`, resuming a partial file with a
/// `Range` request, then checks size and sha256 before renaming it to
/// [target]. A mismatch deletes the partial file. Cancel by cancelling the
/// stream subscription; the partial file is kept for the next attempt.
class ModelDownloader {
  ModelDownloader(this._client);

  final http.Client _client;

  Stream<DownloadProgress> download({
    required Uri url,
    required File target,
    required int expectedBytes,
    required String sha256Hex,
  }) async* {
    final part = File('${target.path}.part');
    await part.parent.create(recursive: true);
    var have = await part.exists() ? await part.length() : 0;
    if (have > expectedBytes) {
      await part.delete();
      have = 0;
    }
    if (have < expectedBytes) {
      yield* _fetch(url, part, have, expectedBytes);
    }
    if (await part.length() != expectedBytes) {
      throw const AppFailure('The download is incomplete. Try again.');
    }
    final digest = await sha256.bind(part.openRead()).first;
    if (digest.toString() != sha256Hex.toLowerCase()) {
      await part.delete();
      throw const AppFailure('Checksum mismatch; the file was discarded.');
    }
    await part.rename(target.path);
    yield (received: expectedBytes, total: expectedBytes);
  }

  Stream<DownloadProgress> _fetch(
    Uri url,
    File part,
    int have,
    int total,
  ) async* {
    final request = http.Request('GET', url);
    if (have > 0) request.headers['Range'] = 'bytes=$have-';
    final response = await _client.send(request);
    final resumed = response.statusCode == 206;
    if (response.statusCode != 200 && !resumed) {
      await response.stream.drain<void>();
      throw AppFailure('Download failed: HTTP ${response.statusCode}.');
    }
    // A server that ignores Range answers 200 with the whole file.
    var received = resumed ? have : 0;
    final sink = part.openWrite(
      mode: resumed ? FileMode.append : FileMode.write,
    );
    try {
      await for (final chunk in response.stream) {
        sink.add(chunk);
        received += chunk.length;
        yield (received: received, total: total);
      }
    } finally {
      await sink.close();
    }
  }
}
