import 'dart:io';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:vscodium_mobile/core/domain/app_failure.dart';
import 'package:vscodium_mobile/features/local_ai/data/model_downloader.dart';

/// Serves [body] on loopback, optionally ignoring `Range`, and records the
/// `Range` header of each request.
class _TestServer {
  _TestServer(this.body, {this.honourRange = true});

  final Uint8List body;
  final bool honourRange;
  final ranges = <String?>[];
  late final HttpServer _server;

  Uri get url => Uri.parse('http://127.0.0.1:${_server.port}/model.gguf');

  Future<void> start() async {
    _server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    _server.listen((request) async {
      final range = request.headers.value('range');
      ranges.add(range);
      final match = range == null
          ? null
          : RegExp(r'bytes=(\d+)-').firstMatch(range);
      if (match != null && honourRange) {
        final from = int.parse(match.group(1)!);
        request.response.statusCode = 206;
        request.response.add(body.sublist(from));
      } else {
        request.response.add(body);
      }
      await request.response.close();
    });
  }

  Future<void> stop() => _server.close(force: true);
}

void main() {
  late Directory dir;
  late Uint8List body;
  late String digest;
  late http.Client client;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('downloader_test');
    body = Uint8List.fromList([
      ...'GGUF'.codeUnits,
      ...List.generate(50000, (i) => i % 251),
    ]);
    digest = sha256.convert(body).toString();
    client = http.Client();
  });

  tearDown(() {
    client.close();
    dir.deleteSync(recursive: true);
  });

  Future<List<DownloadProgress>> run(
    _TestServer server, {
    String? sha,
    bool unverified = false,
  }) => ModelDownloader(client)
      .download(
        url: server.url,
        target: File('${dir.path}/model.gguf'),
        expectedBytes: body.length,
        sha256Hex: unverified ? null : sha ?? digest,
      )
      .toList();

  test('downloads, verifies and renames the file', () async {
    final server = _TestServer(body);
    await server.start();
    addTearDown(server.stop);
    final progress = await run(server);
    expect(progress.last.received, body.length);
    expect(progress.last.total, body.length);
    expect(progress.last.sha256, digest);
    expect(File('${dir.path}/model.gguf').readAsBytesSync(), body);
    expect(File('${dir.path}/model.gguf.part').existsSync(), isFalse);
    expect(server.ranges.single, isNull);
  });

  test('resumes a partial file with a Range request', () async {
    File('${dir.path}/model.gguf.part')
        .writeAsBytesSync(body.sublist(0, 20000));
    final server = _TestServer(body);
    await server.start();
    addTearDown(server.stop);
    await run(server);
    expect(server.ranges.single, 'bytes=20000-');
    expect(File('${dir.path}/model.gguf').readAsBytesSync(), body);
  });

  test('restarts when the server ignores Range', () async {
    File('${dir.path}/model.gguf.part')
        .writeAsBytesSync(body.sublist(0, 20000));
    final server = _TestServer(body, honourRange: false);
    await server.start();
    addTearDown(server.stop);
    await run(server);
    expect(File('${dir.path}/model.gguf').readAsBytesSync(), body);
  });

  test('a corrupt resume is discarded, not kept', () async {
    // Right size and wrong content: the sha256 check must catch it.
    final server = _TestServer(body);
    await server.start();
    addTearDown(server.stop);
    expect(
      run(server, sha: 'f' * 64),
      throwsA(
        isA<AppFailure>().having(
          (e) => e.message,
          'message',
          contains('Checksum'),
        ),
      ),
    );
    await Future<void>.delayed(const Duration(milliseconds: 300));
    expect(File('${dir.path}/model.gguf').existsSync(), isFalse);
    expect(File('${dir.path}/model.gguf.part').existsSync(), isFalse);
  });

  test('an already complete partial file needs no request', () async {
    File('${dir.path}/model.gguf.part').writeAsBytesSync(body);
    final server = _TestServer(body);
    await server.start();
    addTearDown(server.stop);
    await run(server);
    expect(server.ranges, isEmpty);
    expect(File('${dir.path}/model.gguf').existsSync(), isTrue);
  });

  test('cancelling keeps the partial file for a later resume', () async {
    final server = _TestServer(body);
    await server.start();
    addTearDown(server.stop);
    final stream = ModelDownloader(client).download(
      url: server.url,
      target: File('${dir.path}/model.gguf'),
      expectedBytes: body.length,
      sha256Hex: digest,
    );
    await stream.first; // Cancels after the first chunk.
    expect(File('${dir.path}/model.gguf').existsSync(), isFalse);
    expect(File('${dir.path}/model.gguf.part').existsSync(), isTrue);
  });

  test('an HTTP error is reported', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() => server.close(force: true));
    server.listen((request) {
      request.response.statusCode = 404;
      request.response.close();
    });
    expect(
      ModelDownloader(client)
          .download(
            url: Uri.parse('http://127.0.0.1:${server.port}/x'),
            target: File('${dir.path}/model.gguf'),
            expectedBytes: 10,
            sha256Hex: digest,
          )
          .toList(),
      throwsA(isA<AppFailure>()),
    );
  });

  test(
    'without a hash the file is accepted and its hash is reported',
    () async {
      final server = _TestServer(body);
      await server.start();
      addTearDown(server.stop);
      final progress = await run(server, unverified: true);
      expect(progress.last.sha256, digest);
      expect(File('${dir.path}/model.gguf').existsSync(), isTrue);
    },
  );

  test('a file without the GGUF magic bytes is discarded', () async {
    final fake = Uint8List.fromList(List.filled(1000, 7));
    final server = _TestServer(fake);
    await server.start();
    addTearDown(server.stop);
    await expectLater(
      ModelDownloader(client)
          .download(
            url: server.url,
            target: File('${dir.path}/model.gguf'),
            expectedBytes: fake.length,
            sha256Hex: sha256.convert(fake).toString(),
          )
          .toList(),
      throwsA(
        isA<AppFailure>().having((e) => e.message, 'message', contains('GGUF')),
      ),
    );
    expect(File('${dir.path}/model.gguf').existsSync(), isFalse);
    expect(File('${dir.path}/model.gguf.part').existsSync(), isFalse);
  });
}
