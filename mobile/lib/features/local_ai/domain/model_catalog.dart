/// The optional vision projector (`mmproj`) that goes with a model.
class ProjectorSpec {
  const ProjectorSpec({
    required this.file,
    required this.bytes,
    required this.sha256,
  });

  final String file;
  final int bytes;
  final String sha256;
}

/// A GGUF file the app can download: from the built-in catalog (repo, file
/// name, size and sha256 read from the Hugging Face tree API,
/// `/api/models/<repo>/tree/main`) or added by the user.
class CatalogModel {
  const CatalogModel({
    required this.title,
    required this.file,
    this.repo = '',
    this.bytes,
    this.sha256,
    this.directUrl,
    this.minRamGb = 0,
    this.priority = 0,
    this.lowQuality = false,
    this.supportsThinking = false,
    this.projector,
    this.custom = false,
    this.localSha256,
  });

  final String title;
  final String file;
  final String repo;

  /// Null only while unresolved (the fine-tune slot, until downloaded).
  final int? bytes;

  /// Null means "unverified": the download is not checked against a hash.
  final String? sha256;

  /// Set for models added by URL instead of Hugging Face repo and file.
  final Uri? directUrl;

  /// Device memory, in GB, this model runs well on.
  final int minRamGb;

  /// Breaks ties when picking the default for a device; higher wins.
  final int priority;
  final bool lowQuality;
  final bool supportsThinking;
  final ProjectorSpec? projector;
  final bool custom;

  /// The hash computed after downloading an unverified file.
  final String? localSha256;

  Uri get url =>
      directUrl ?? Uri.https('huggingface.co', '/$repo/resolve/main/$file');

  /// Where the projector comes from; shared by every quantisation of a repo.
  Uri? get projectorUrl => projector == null
      ? null
      : Uri.https('huggingface.co', '/$repo/resolve/main/${projector!.file}');

  /// Local name of the projector file. It is not listed as a model.
  String? get projectorFile => projector == null
      ? null
      : '${repo.replaceAll('/', '__')}__${projector!.file}';

  CatalogModel copyWith({int? bytes, String? sha256, String? localSha256}) =>
      CatalogModel(
        title: title,
        file: file,
        repo: repo,
        bytes: bytes ?? this.bytes,
        sha256: sha256 ?? this.sha256,
        directUrl: directUrl,
        minRamGb: minRamGb,
        priority: priority,
        lowQuality: lowQuality,
        supportsThinking: supportsThinking,
        projector: projector,
        custom: custom,
        localSha256: localSha256 ?? this.localSha256,
      );
}

enum ModelFit { recommended, tight, tooLarge }

/// Phones report slightly less than their nominal memory, so a model rated
/// for N GB is recommended from 0.9 N and tight from 0.75 N (decimal GB).
/// Custom models have no rating and are never blocked.
ModelFit fitFor(CatalogModel model, int? ramBytes) {
  if (ramBytes == null || model.minRamGb == 0) return ModelFit.tight;
  final gb = ramBytes / 1e9;
  if (gb >= model.minRamGb * 0.9) return ModelFit.recommended;
  return gb >= model.minRamGb * 0.75 ? ModelFit.tight : ModelFit.tooLarge;
}

/// The model to suggest first, or null if the memory is unknown. Among the
/// models that fit comfortably it prefers higher [CatalogModel.priority]
/// (the fine-tune, then Qwen3.5-4B IQ4_XS), then the largest model.
/// Lower-quality and custom entries are never suggested.
CatalogModel? recommendedModel(List<CatalogModel> catalog, int? ramBytes) {
  if (ramBytes == null) return null;
  CatalogModel? best;
  for (final model in catalog) {
    if (model.custom || model.lowQuality || model.minRamGb == 0) continue;
    if (fitFor(model, ramBytes) != ModelFit.recommended) continue;
    if (best == null ||
        model.priority > best.priority ||
        (model.priority == best.priority && model.minRamGb > best.minRamGb)) {
      best = model;
    }
  }
  return best;
}
