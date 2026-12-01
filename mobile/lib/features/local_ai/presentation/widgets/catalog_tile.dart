import 'package:material_ui/material_ui.dart';

import '../../../../core/domain/format_bytes.dart';
import '../../data/model_downloader.dart';
import '../../domain/model_catalog.dart';

class CatalogTile extends StatelessWidget {
  const CatalogTile({
    required this.model,
    required this.fit,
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
  final bool installed;
  final DownloadProgress? progress;
  final bool selected;
  final VoidCallback onDownload;
  final VoidCallback onPause;
  final VoidCallback onDelete;
  final VoidCallback onSelect;

  String get _fitLabel => switch (fit) {
    ModelFit.recommended => 'Recommended for this device',
    ModelFit.tight => 'May be slow or run out of memory',
    ModelFit.tooLarge => 'Too large for this device',
  };

  @override
  Widget build(BuildContext context) {
    final downloading = progress;
    return ListTile(
      leading: installed
          ? Icon(selected ? Icons.radio_button_checked : Icons.radio_button_off)
          : const Icon(Icons.memory_outlined),
      title: Text(model.title),
      subtitle: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text('${formatBytes(model.bytes)} · $_fitLabel'),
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
          : installed
          ? IconButton(
              tooltip: 'Delete',
              onPressed: onDelete,
              icon: const Icon(Icons.delete_outline),
            )
          : IconButton(
              tooltip: 'Download',
              onPressed: fit == ModelFit.tooLarge ? null : onDownload,
              icon: const Icon(Icons.download_outlined),
            ),
    );
  }
}
