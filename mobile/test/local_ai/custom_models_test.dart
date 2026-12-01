import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:vscodium_mobile/core/domain/app_failure.dart';
import 'package:vscodium_mobile/features/local_ai/data/model_resolver.dart';
import 'package:vscodium_mobile/features/local_ai/domain/custom_model_store.dart';

const hash = 'a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90';

Matcher failure(String part) => throwsA(
  isA<AppFailure>().having((e) => e.message, 'message', contains(part)),
);

void main() {
  late HttpServer server;
  late ModelResolver resolver;
  late http.Client client;

  setUp(() async {
    client = http.Client();
    server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    server.listen((request) async {
      final path = request.uri.path;
      if (path == '/api/models/owner/tune/tree/main') {
        request.response.write(
          jsonEncode([
            {
              'path': 'tune-IQ4_XS.gguf',
              'size': 123456,
              'lfs': {'oid': hash},
            },
            {'path': 'README.md', 'size': 10},
          ]),
        );
      } else if (path == '/files/model.gguf') {
        request.response.headers.contentLength = 4242;
        if (request.method == 'GET') request.response.add(List.filled(4242, 0));
      } else if (path == '/files/nosize.gguf') {
        request.response.headers.chunkedTransferEncoding = true;
      } else {
        request.response.statusCode = 404;
      }
      await request.response.close();
    });
    final base = Uri.parse('http://127.0.0.1:${server.port}');
    resolver = ModelResolver(client, hub: base, allowHttp: true);
  });

  tearDown(() async {
    client.close();
    await server.close(force: true);
  });

  String link(String path) => 'http://127.0.0.1:${server.port}$path';

  group('Hugging Face entry', () {
    test('reads size and sha256 from the tree API', () async {
      final model = await resolver.fromHub(' owner/tune ', 'tune-IQ4_XS.gguf');
      expect(model.bytes, 123456);
      expect(model.sha256, hash);
      expect(model.custom, isTrue);
      expect(model.file, 'tune-IQ4_XS.gguf');
    });

    test('rejects bad repos, non-gguf files, missing files and 404s', () async {
      await expectLater(
        resolver.fromHub('nonsense', 'a.gguf'),
        failure('owner/name'),
      );
      await expectLater(
        resolver.fromHub('owner/tune', 'a.bin'),
        failure('.gguf'),
      );
      await expectLater(
        resolver.fromHub('owner/tune', 'other.gguf'),
        failure('not in'),
      );
      await expectLater(
        resolver.fromHub('owner/none', 'a.gguf'),
        failure('HTTP 404'),
      );
    });
  });

  group('URL entry', () {
    test('sizes the file with HEAD and is unverified without a hash', () async {
      final model = await resolver.fromUrl(link('/files/model.gguf'));
      expect(model.bytes, 4242);
      expect(model.sha256, isNull);
      expect(model.file, 'model.gguf');
    });

    test('keeps a pasted sha256, lowercased', () async {
      final model = await resolver.fromUrl(
        link('/files/model.gguf'),
        sha256: hash.toUpperCase(),
      );
      expect(model.sha256, hash);
    });

    test('rejects http, non-gguf, bad hashes, 404 and unknown size', () async {
      await expectLater(
        ModelResolver(client).fromUrl(link('/files/model.gguf')),
        failure('https://'),
      );
      await expectLater(
        resolver.fromUrl(link('/files/model.bin')),
        failure('.gguf'),
      );
      await expectLater(
        resolver.fromUrl(link('/files/model.gguf'), sha256: 'abc'),
        failure('64'),
      );
      await expectLater(
        resolver.fromUrl(link('/files/zzz.gguf')),
        failure('HTTP 404'),
      );
      await expectLater(
        resolver.fromUrl(link('/files/nosize.gguf')),
        failure('size'),
      );
    });
  });

  test('custom models survive a save and load; bad rows are skipped', () async {
    final model = await resolver.fromUrl(link('/files/model.gguf'));
    final raw = encodeCustomModels([
      model.copyWith(localSha256: hash),
      await resolver.fromHub('owner/tune', 'tune-IQ4_XS.gguf'),
    ]);
    final restored = decodeCustomModels(raw);
    expect(restored.map((m) => m.file), ['model.gguf', 'tune-IQ4_XS.gguf']);
    expect(restored.first.localSha256, hash);
    expect(restored.first.directUrl, model.directUrl);
    expect(restored.last.sha256, hash);
    expect(
      decodeCustomModels('[{"oops":1},{"title":"t","file":"a.gguf"}]'),
      hasLength(1),
    );
    expect(decodeCustomModels('{}'), isEmpty);
  });
}
