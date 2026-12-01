import 'package:flutter_test/flutter_test.dart';
import 'package:vscodium_mobile/core/domain/app_failure.dart';

import '../fakes/workspace_harness.dart';

final throwsFailure = throwsA(isA<AppFailure>());

void main() {
  final harness = WorkspaceHarness()..register();

  test('creates and lists projects; duplicates are refused', () async {
    await harness.repo.createProject('alpha');
    expect(await harness.repo.listProjects(), ['alpha', 'demo']);
    await expectLater(harness.repo.createProject('demo'), throwsFailure);
  });

  test('creates, writes, reads and lists nested files', () async {
    await harness.repo.createDirectory('demo', '', 'src');
    final path = await harness.repo.createFile('demo', 'src', 'main.rs');
    expect(path, 'src/main.rs');
    expect(await harness.repo.readFile('demo', path), '');
    await harness.repo.writeFile('demo', path, 'fn main() {}\r\n// ✓\r\n');
    expect(
      await harness.repo.readFile('demo', path),
      'fn main() {}\r\n// ✓\r\n',
    );
    expect(await harness.paths(), ['src', 'src/main.rs']);
  });

  test('creating never overwrites', () async {
    await harness.repo.createFile('demo', '', 'a.txt');
    await harness.repo.writeFile('demo', 'a.txt', 'keep');
    await expectLater(
      harness.repo.createFile('demo', '', 'a.txt'),
      throwsFailure,
    );
    expect(await harness.repo.readFile('demo', 'a.txt'), 'keep');
  });

  test('renames files and folders without overwriting', () async {
    await harness.repo.createFile('demo', '', 'a.txt');
    await harness.repo.createFile('demo', '', 'b.txt');
    await harness.repo.writeFile('demo', 'b.txt', 'keep');
    await expectLater(
      harness.repo.rename('demo', 'a.txt', 'b.txt'),
      throwsFailure,
    );
    expect(await harness.repo.readFile('demo', 'b.txt'), 'keep');
    expect(await harness.repo.rename('demo', 'a.txt', 'c.txt'), 'c.txt');
    await harness.repo.createDirectory('demo', '', 'old');
    await harness.repo.createFile('demo', 'old', 'x');
    await harness.repo.rename('demo', 'old', 'new');
    expect(await harness.paths(), ['b.txt', 'c.txt', 'new', 'new/x']);
  });

  test('allows a case-only rename', () async {
    await harness.repo.createFile('demo', '', 'readme.md');
    await harness.repo.rename('demo', 'readme.md', 'README.md');
    expect(await harness.paths(), ['README.md']);
  });
}
