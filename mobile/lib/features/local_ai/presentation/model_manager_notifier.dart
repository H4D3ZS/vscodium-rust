import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/domain/app_failure.dart';
import '../data/model_downloader.dart';
import '../data/model_store.dart';
import '../domain/model_catalog.dart';
import 'local_ai_providers.dart';

class ModelManagerState {
  const ModelManagerState({
    this.installed = const [],
    this.usedBytes = 0,
    this.ramBytes,
    this.downloads = const {},
    this.error,
  });

  final List<InstalledModel> installed;
  final int usedBytes;
  final int? ramBytes;

  /// Progress by file name for downloads in flight.
  final Map<String, DownloadProgress> downloads;
  final String? error;

  ModelManagerState copyWith({
    List<InstalledModel>? installed,
    int? usedBytes,
    int? ramBytes,
    Map<String, DownloadProgress>? downloads,
    String? Function()? error,
  }) => ModelManagerState(
    installed: installed ?? this.installed,
    usedBytes: usedBytes ?? this.usedBytes,
    ramBytes: ramBytes ?? this.ramBytes,
    downloads: downloads ?? this.downloads,
    error: error == null ? this.error : error(),
  );
}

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
    state = state.copyWith(
      installed: installed,
      usedBytes: used,
      ramBytes: ram,
    );
  }

  void start(CatalogModel model) {
    if (_active.containsKey(model.file)) return;
    _setDownload(model.file, (received: 0, total: model.bytes));
    state = state.copyWith(error: () => null);
    _run(model);
  }

  Future<void> _run(CatalogModel model) async {
    try {
      final target = await ref.read(modelStoreProvider).fileFor(model.file);
      final done = _finished[model.file] = Completer<void>();
      _active[model.file] = ref
          .read(modelDownloaderProvider)
          .download(
            url: model.url,
            target: target,
            expectedBytes: model.bytes,
            sha256Hex: model.sha256,
          )
          .listen(
            (progress) => _setDownload(model.file, progress),
            onError: done.completeError,
            onDone: done.complete,
          );
      await done.future;
    } catch (error) {
      state = state.copyWith(error: () => describeError(error));
    } finally {
      _active.remove(model.file);
      _finished.remove(model.file);
      state = state.copyWith(
        downloads: {...state.downloads}..remove(model.file),
      );
      await refresh();
    }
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
