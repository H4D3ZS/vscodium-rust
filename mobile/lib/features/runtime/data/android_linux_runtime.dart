import 'dart:io';

import '../../../core/domain/app_failure.dart';
import '../domain/runtime.dart';
import 'android_bootstrap.dart';
import 'proot_command.dart';

/// Starts an executable on a pseudo-terminal. Replaced by a fake in tests.
typedef ProcessSpawner = RuntimeProcess Function(
  String executable,
  List<String> arguments, {
  required Map<String, String> environment,
  required int rows,
  required int columns,
});

/// An Alpine Linux userland run through proot from the app's own files.
///
/// Android 10+ forbids executing files an app wrote itself, so nothing is
/// exec'd from the data directory: `proot` is a native library inside the APK,
/// and it loads the rootfs's binaries itself.
class AndroidLinuxRuntime extends Runtime {
  AndroidLinuxRuntime({
    required this.layout,
    required this.spawn,
    required this.bootstrapper,
  });

  final Future<AndroidLayout> Function() layout;
  final ProcessSpawner spawn;
  final AndroidBootstrap bootstrapper;

  @override
  String get name => 'Alpine Linux (proot)';

  @override
  RuntimeCapabilities get capabilities => const RuntimeCapabilities(
    terminal: true,
    git: true,
    run: true,
    staticPreview: true,
  );

  @override
  Future<bool> isReady() async => File((await layout()).marker).exists();

  @override
  Stream<BootstrapEvent> bootstrap() async* {
    yield* bootstrapper.run(await layout());
  }

  @override
  Future<RuntimeProcess> start({
    required String project,
    String? command,
    int rows = 24,
    int columns = 80,
  }) async {
    final paths = await layout();
    if (!await isReady()) {
      throw const AppFailure('Set up the Linux environment first.');
    }
    await Directory(paths.tmp).create(recursive: true);
    return spawn(
      paths.proot,
      prootArguments(paths, project: project, command: command),
      environment: prootEnvironment(paths),
      rows: rows,
      columns: columns,
    );
  }
}
