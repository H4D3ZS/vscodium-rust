import 'dart:io';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';

import '../../chat/presentation/chat_providers.dart';
import '../data/device_ram_plus.dart';
import '../data/llamadart_engine.dart';
import '../data/model_downloader.dart';
import '../data/model_store.dart';
import '../domain/local_engine.dart';
import 'model_manager_notifier.dart';

final modelStoreProvider = Provider<ModelStore>(
  (ref) => ModelStore(() async {
    final dir = await getApplicationSupportDirectory();
    return Directory(p.join(dir.path, 'models'));
  }),
);

final deviceRamProvider = Provider<DeviceRam>((ref) => const DeviceRamPlus());

final localEngineProvider = Provider<LocalEngine>((ref) {
  final engine = LlamadartEngine();
  ref.onDispose(engine.unload);
  return engine;
});

final modelDownloaderProvider = Provider<ModelDownloader>(
  (ref) => ModelDownloader(ref.watch(httpClientProvider)),
);

final modelManagerProvider =
    NotifierProvider<ModelManagerNotifier, ModelManagerState>(
      ModelManagerNotifier.new,
    );
