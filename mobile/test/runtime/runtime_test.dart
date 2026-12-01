import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:vscodium_mobile/core/domain/app_failure.dart';
import 'package:vscodium_mobile/features/runtime/data/android_bootstrap.dart';
import 'package:vscodium_mobile/features/runtime/data/android_linux_runtime.dart';
import 'package:vscodium_mobile/features/runtime/data/ios_runtime.dart';
import 'package:vscodium_mobile/features/runtime/data/proot_command.dart';
import 'package:vscodium_mobile/features/runtime/domain/runtime.dart';

import '../fakes/fake_runtime.dart';

void main() {
  late Directory dir;
  late AndroidLayout layout;
  late List<({String exe, List<String> args, Map<String, String> env})> spawned;
  late AndroidLinuxRuntime runtime;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('runtime_test');
    layout = AndroidLayout(
      nativeLibDir: '${dir.path}/lib',
      filesDir: '${dir.path}/files',
      projectsDir: '${dir.path}/projects',
    );
    spawned = [];
    runtime = AndroidLinuxRuntime(
      layout: () async => layout,
      spawn:
          (exe, args, {required environment, required rows, required columns}) {
            spawned.add((exe: exe, args: args, env: environment));
            return FakeProcess(stdout: 'hello\n', code: 3);
          },
      bootstrapper: AndroidBootstrap(http.Client()),
    );
  });

  tearDown(() => dir.deleteSync(recursive: true));

  void markReady() {
    Directory(layout.rootfs).createSync(recursive: true);
    File(layout.marker).writeAsStringSync('ok');
  }

  test('refuses to start before the userland is installed', () async {
    expect(await runtime.isReady(), isFalse);
    expect(
      runtime.start(project: 'demo', command: 'ls'),
      throwsA(isA<AppFailure>()),
    );
    expect(spawned, isEmpty);
  });

  test('starts commands through proot with the project mounted', () async {
    markReady();
    await runtime.start(project: 'demo', command: 'python3 main.py');
    final call = spawned.single;
    expect(call.exe, layout.proot);
    expect(call.args, containsAllInOrder(['-r', layout.rootfs]));
    expect(call.args, containsAllInOrder(['-w', '/projects/demo']));
    expect(call.args, contains('${layout.projectsDir}:/projects'));
    expect(call.args.sublist(call.args.length - 2), ['-c', 'python3 main.py']);
    expect(call.env['PROOT_LOADER'], endsWith('libproot-loader.so'));
    expect(call.env['LD_LIBRARY_PATH'], layout.libs);
  });

  test('an interactive shell is a login shell at the projects root', () async {
    markReady();
    await runtime.start(project: '');
    expect(spawned.single.args.last, '-l');
    expect(spawned.single.args, containsAllInOrder(['-w', '/projects']));
  });

  test('exec returns the output and exit code', () async {
    markReady();
    final result = await runtime.exec('echo hello', project: 'demo');
    expect(result.exitCode, 3);
    expect(result.output, 'hello\n');
  });

  test('reports git, run and terminal as available on Android', () {
    expect(runtime.capabilities.git, isTrue);
    expect(runtime.capabilities.run, isTrue);
    expect(runtime.capabilities.terminal, isTrue);
  });

  test('the iOS runtime only supports static preview', () async {
    const ios = IosRuntime();
    expect(ios.capabilities.staticPreview, isTrue);
    expect(ios.capabilities.run, isFalse);
    expect(ios.capabilities.git, isFalse);
    expect(await ios.isReady(), isFalse);
    expect(
      ios.start(project: 'demo', command: 'ls'),
      throwsA(
        isA<RuntimeUnsupported>().having(
          (e) => e.message,
          'message',
          contains('not supported on iOS yet'),
        ),
      ),
    );
    expect(ios.exec('ls'), throwsA(isA<RuntimeUnsupported>()));
  });

  test('parses the Alpine minirootfs entry from the release index', () {
    final yaml =
        '''
- branch: v3.24
  arch: aarch64
  flavor: alpine-netboot
  file: alpine-netboot-3.24.4-aarch64.tar.gz
  sha256: ${'a' * 64}
-
  arch: aarch64
  flavor: alpine-minirootfs
  file: alpine-minirootfs-3.24.4-aarch64.tar.gz
  size: 4029843
  sha256: ${'b' * 64}
''';
    final release = parseMinirootfs(yaml);
    expect(release.file, 'alpine-minirootfs-3.24.4-aarch64.tar.gz');
    expect(release.sha256, 'b' * 64);
    expect(() => parseMinirootfs('nothing'), throwsA(isA<AppFailure>()));
  });
}
