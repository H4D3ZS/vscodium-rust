import 'dart:io';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';

import '../../chat/presentation/chat_providers.dart';
import '../../settings/domain/app_settings.dart';
import '../../settings/presentation/settings_providers.dart';
import '../data/device_ram_plus.dart';
import '../data/llamadart_engine.dart';
import '../data/model_downloader.dart';
import '../data/model_resolver.dart';
import '../data/model_store.dart';
import '../data/prefs_custom_model_store.dart';
import '../domain/catalog_entries.dart';
import '../domain/custom_model_store.dart';
import '../domain/local_engine.dart';
import '../domain/model_catalog.dart';
import 'custom_models_notifier.dart';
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

final modelResolverProvider = Provider<ModelResolver>(
  (ref) => ModelResolver(ref.watch(httpClientProvider)),
);

final customModelStoreProvider = Provider<CustomModelStore>(
  (ref) => PrefsCustomModelStore(),
);

final customModelsProvider =
    NotifierProvider<CustomModelsNotifier, List<CatalogModel>>(
      CustomModelsNotifier.new,
    );

/// Built-in models (plus the fine-tune once configured), then the user's.
final catalogProvider = Provider<List<CatalogModel>>(
  (ref) => [...builtInCatalog(), ...ref.watch(customModelsProvider)],
);

final modelManagerProvider =
    NotifierProvider<ModelManagerNotifier, ModelManagerState>(
      ModelManagerNotifier.new,
    );

/// Whether chat can take a screenshot: on-device, and the selected model's
/// vision projector is downloaded.
final visionReadyProvider = Provider<bool>((ref) {
  final settings = ref.watch(settingsProvider);
  final projector = projectorFileFor(settings.localModel);
  return settings.mode == BackendMode.onDevice &&
      projector != null &&
      ref
          .watch(modelManagerProvider.select((s) => s.projectors))
          .contains(projector);
});
