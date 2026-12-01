import '../data/model_downloader.dart';
import '../data/model_store.dart';

class ModelManagerState {
  const ModelManagerState({
    this.installed = const [],
    this.projectors = const {},
    this.visionWanted = const {},
    this.usedBytes = 0,
    this.ramBytes,
    this.downloads = const {},
    this.error,
  });

  final List<InstalledModel> installed;

  /// Local file names of the downloaded vision projectors.
  final Set<String> projectors;

  /// Models whose projector the user switched on. Off by default.
  final Set<String> visionWanted;
  final int usedBytes;
  final int? ramBytes;

  /// Progress by file name for downloads in flight.
  final Map<String, DownloadProgress> downloads;
  final String? error;

  ModelManagerState copyWith({
    List<InstalledModel>? installed,
    Set<String>? projectors,
    Set<String>? visionWanted,
    int? usedBytes,
    int? ramBytes,
    Map<String, DownloadProgress>? downloads,
    String? Function()? error,
  }) => ModelManagerState(
    installed: installed ?? this.installed,
    projectors: projectors ?? this.projectors,
    visionWanted: visionWanted ?? this.visionWanted,
    usedBytes: usedBytes ?? this.usedBytes,
    ramBytes: ramBytes ?? this.ramBytes,
    downloads: downloads ?? this.downloads,
    error: error == null ? this.error : error(),
  );
}
