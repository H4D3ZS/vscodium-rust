import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:vscodium_mobile/core/domain/app_failure.dart';

import '../fakes/workspace_harness.dart';

final throwsFailure = throwsA(isA<AppFailure>());

void main() {
  final harness = WorkspaceHarness()..register();

  test('refuses paths and names that leave the project', () async {
    await File('${harness.temp.path}/secret').writeAsString('s');
    await expectLater(
      harness.repo.readFile('demo', '../../secret'),
      throwsFailure,
    );
    await expectLater(
      harness.repo.readFile('demo', '/etc/hosts'),
      throwsFailure,
    );
    await expectLater(
      harness.repo.writeFile('..', 'secret', 'x'),
      throwsFailure,
    );
    await expectLater(
      harness.repo.createFile('demo', '', '../evil'),
      throwsFailure,
    );
    await expectLater(harness.repo.createProject('a/b'), throwsFailure);
    await harness.repo.createFile('demo', '', 'f');
    await expectLater(harness.repo.rename('demo', 'f', '..'), throwsFailure);
    expect(await File('${harness.temp.path}/secret').readAsString(), 's');
  });

  test('does not follow symbolic links', () async {
    await File('${harness.temp.path}/secret').writeAsString('s');
    await Link('${harness.temp.path}/projects/demo/out')
        .create(harness.temp.path);
    expect(await harness.paths(), isEmpty);
    await expectLater(
      harness.repo.readFile('demo', 'out/secret'),
      throwsFailure,
    );
  });

  test('rejects binary, non-UTF-8 and oversized files', () async {
    final root = '${harness.temp.path}/projects/demo';
    await File('$root/bin').writeAsBytes([1, 0, 2]);
    await File('$root/latin1').writeAsBytes(latin1.encode('café'));
    await File('$root/big').writeAsBytes(List.filled((1 << 20) + 1, 65));
    for (final name in ['bin', 'latin1', 'big', 'missing']) {
      await expectLater(harness.repo.readFile('demo', name), throwsFailure);
    }
  });

  test('writing leaves no temporary file behind', () async {
    await harness.repo.writeFile('demo', 'a', 'one');
    await harness.repo.writeFile('demo', 'a', 'two');
    expect(await harness.paths(), ['a']);
  });

  test('caps how many entries are listed', () async {
    final small = harness.open(maxEntries: 1);
    await small.createFile('demo', '', 'a');
    await small.createFile('demo', '', 'b');
    await expectLater(small.listEntries('demo'), throwsFailure);
  });

  test('overlapping saves all succeed and stay whole', () async {
    for (var round = 0; round < 20; round++) {
      await Future.wait([
        for (var i = 0; i < 4; i++)
          harness.repo.writeFile('demo', 'f', '$i' * 50000),
      ]);
      final text = await harness.repo.readFile('demo', 'f');
      expect(text, text[0] * 50000);
    }
    expect(await harness.paths(), ['f']);
  });
}
