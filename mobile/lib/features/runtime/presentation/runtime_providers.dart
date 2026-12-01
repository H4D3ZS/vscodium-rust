import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';

import '../../chat/presentation/chat_providers.dart';
import '../data/android_bootstrap.dart';
import '../data/android_linux_runtime.dart';
import '../data/ios_runtime.dart';
import '../data/proot_command.dart';
import '../data/pty_process.dart';
import '../domain/runtime.dart';

Future<AndroidLayout> _androidLayout() async {
  const channel = MethodChannel('vscodium/runtime');
  final files = await getApplicationSupportDirectory();
  final documents = await getApplicationDocumentsDirectory();
  return AndroidLayout(
    nativeLibDir: (await channel.invokeMethod<String>('nativeLibraryDir'))!,
    filesDir: files.path,
    projectsDir: p.join(documents.path, 'projects'),
  );
}

final runtimeProvider = Provider<Runtime>(
  (ref) => Platform.isAndroid
      ? AndroidLinuxRuntime(
          layout: _androidLayout,
          spawn: PtyProcess.spawn,
          bootstrapper: AndroidBootstrap(ref.watch(httpClientProvider)),
        )
      : const IosRuntime(),
);

/// Whether the userland is installed; invalidate after bootstrapping.
final runtimeReadyProvider = FutureProvider.autoDispose<bool>(
  (ref) => ref.watch(runtimeProvider).isReady(),
);
