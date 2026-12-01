import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/domain/app_failure.dart';
import '../data/model_downloader.dart';
import '../domain/model_catalog.dart';
import 'local_ai_providers.dart';
import 'model_manager_state.dart';

export 'model_manager_state.dart';

class ModelManagerNotifier extends Notifier<ModelManagerState> {
  final _active = <String, StreamSubscription<DownloadProgress>>{};
  final _finished = <String, Completer<void>>{};

  @override
  ModelManagerState build() {
    ref.onDispose(() {
      for (final subscription in _active.values) {
        subscription.cancel();
      }
    });
    Future.microtask(refresh);
    return const ModelManagerState();
  }

  Future<void> refresh() async {
    final store = ref.read(modelStoreProvider);
    final ram = await ref.read(deviceRamProvider).totalBytes();
    final installed = await store.installed();
    final used = await store.usedBytes();
    final projectors = <String>{
      for (final model in ref.read(catalogProvider))
        if (model.projectorFile case final name?)
          if (await store.pathOf(name) != null) name,
    };
    state = state.copyWith(
      installed: installed,
      usedBytes: used,
      ramBytes: ram,
      projectors: projectors,
    );
  }

  /// Downloads the model, and its projector if vision is switched on.
  void start(CatalogModel model) {
    if (_active.containsKey(model.file)) return;
    _setDownload(model.file, DownloadProgress(0, model.bytes ?? 1));
    state = state.copyWith(error: () => null);
    _guard(model.file, () async {
      final resolved = await _resolve(model);
      final hash = await _fetch(
        key: resolved.file,
        url: resolved.url,
        bytes: resolved.bytes!,
        sha256: resolved.sha256,
      );
      if (hash == null) return; // Paused.
      if (resolved.custom && resolved.sha256 == null) {
        await ref
            .read(customModelsProvider.notifier)
            .recordHash(resolved.file, hash);
      }
      if (state.visionWanted.contains(model.file)) await _projector(model);
    });
  }

  /// The fine-tune slot has no size or hash until it is looked up.
  Future<CatalogModel> _resolve(CatalogModel model) async {
    if (model.bytes != null) return model;
    final found = await ref
        .read(modelResolverProvider)
        .fromHub(model.repo, model.file);
    return model.copyWith(bytes: found.bytes, sha256: found.sha256);
  }

  /// Switches the vision projector on (downloading it if the model is
  /// already installed) or off (deleting it).
  void setVision(CatalogModel model, bool on) {
    final wanted = {...state.visionWanted};
    on ? wanted.add(model.file) : wanted.remove(model.file);
    state = state.copyWith(visionWanted: wanted);
    final installed = state.installed.any((m) => m.file == model.file);
    final name = model.projectorFile;
    if (on && installed) {
      _guard(name!, () => _projector(model));
    } else if (!on && name != null) {
      ref.read(modelStoreProvider).delete(name).then((_) => refresh());
    }
  }

  Future<void> _projector(CatalogModel model) async {
    final spec = model.projector!;
    _setDownload(model.projectorFile!, DownloadProgress(0, spec.bytes));
    await _fetch(
      key: model.projectorFile!,
      url: model.projectorUrl!,
      bytes: spec.bytes,
      sha256: spec.sha256,
    );
  }

  /// Runs [work], reporting its failure and always cleaning up [key].
  Future<void> _guard(String key, Future<void> Function() work) async {
    try {
      await work();
    } catch (error) {
      state = state.copyWith(error: () => describeError(error));
    } finally {
      state = state.copyWith(downloads: {...state.downloads}..remove(key));
      await refresh();
    }
  }

  /// Downloads one file; returns its sha256 unless it was paused.
  Future<String?> _fetch({
    required String key,
    required Uri url,
    required int bytes,
    String? sha256,
  }) async {
    final target = await ref.read(modelStoreProvider).fileFor(key);
    final done = _finished[key] = Completer<void>();
    String? hash;
    _active[key] = ref
        .read(modelDownloaderProvider)
        .download(
          url: url,
          target: target,
          expectedBytes: bytes,
          sha256Hex: sha256,
        )
        .listen(
          (progress) {
            _setDownload(key, progress);
            hash = progress.sha256 ?? hash;
          },
          onError: done.completeError,
          onDone: done.complete,
        );
    try {
      await done.future;
    } finally {
      _active.remove(key);
      _finished.remove(key);
    }
    return hash;
  }

  /// Stops the download but keeps the partial file so it can resume.
  void pause(String file) {
    _active[file]?.cancel();
    final done = _finished[file];
    if (done != null && !done.isCompleted) done.complete();
  }

  Future<void> delete(String file) async {
    await ref.read(modelStoreProvider).delete(file);
    await refresh();
  }

  void _setDownload(String file, DownloadProgress progress) =>
      state = state.copyWith(downloads: {...state.downloads, file: progress});
}
