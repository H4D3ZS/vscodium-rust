import 'package:material_ui/material_ui.dart';

import '../../../../core/domain/format_bytes.dart';
import '../../data/model_downloader.dart';
import '../../domain/model_catalog.dart';

class CatalogTile extends StatelessWidget {
  const CatalogTile({
    required this.model,
    required this.fit,
    required this.isDefault,
    required this.installed,
    required this.progress,
    required this.selected,
    required this.onDownload,
    required this.onPause,
    required this.onDelete,
    required this.onSelect,
    super.key,
  });

  final CatalogModel model;
  final ModelFit fit;

  /// The model suggested first for this device.
  final bool isDefault;
  final bool installed;
  final DownloadProgress? progress;
  final bool selected;
  final VoidCallback onDownload;
  final VoidCallback onPause;
  final VoidCallback onDelete;
  final VoidCallback onSelect;

  String get _fitLabel => switch (fit) {
    ModelFit.recommended =>
      isDefault ? 'Default for this device' : 'Runs well on this device',
    ModelFit.tight => model.custom ? '' : 'May be slow or run out of memory',
    ModelFit.tooLarge => 'Too large for this device',
  };

  String get _size => model.bytes == null
      ? 'Size shown when downloaded'
      : formatBytes(model.bytes!);

  /// Custom files without a given hash are flagged until hashed locally.
  String get _trust {
    if (!model.custom || model.sha256 != null) return '';
    final local = model.localSha256;
    return local == null
        ? 'unverified'
        : 'unverified, sha256 ${local.substring(0, 12)}…';
  }

  @override
  Widget build(BuildContext context) {
    final downloading = progress;
    final details = [
      _size,
      _fitLabel,
      if (model.lowQuality) 'lower quality',
      _trust,
    ].where((part) => part.isNotEmpty).join(' · ');
    return ListTile(
      leading: installed
          ? Icon(selected ? Icons.radio_button_checked : Icons.radio_button_off)
          : const Icon(Icons.memory_outlined),
      title: Text(model.title),
      subtitle: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(details),
          if (downloading != null)
            LinearProgressIndicator(
              value: downloading.received / downloading.total,
            ),
        ],
      ),
      onTap: installed ? onSelect : null,
      trailing: downloading != null
          ? IconButton(
              tooltip: 'Pause',
              onPressed: onPause,
              icon: const Icon(Icons.pause),
            )
          : Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                if (!installed)
                  IconButton(
                    tooltip: 'Download',
                    onPressed: fit == ModelFit.tooLarge ? null : onDownload,
                    icon: const Icon(Icons.download_outlined),
                  ),
                // A built-in model has nothing to delete until it is
                // downloaded; a custom one can also be removed from the list.
                if (installed || model.custom)
                  IconButton(
                    tooltip: installed ? 'Delete' : 'Remove from list',
                    onPressed: onDelete,
                    icon: const Icon(Icons.delete_outline),
                  ),
              ],
            ),
    );
  }
}
