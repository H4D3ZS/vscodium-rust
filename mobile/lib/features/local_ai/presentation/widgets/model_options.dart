import 'package:material_ui/material_ui.dart';

import '../../../../core/domain/format_bytes.dart';
import '../../domain/model_catalog.dart';

/// Per-model switches shown under a tile: vision projector and thinking.
class ModelOptions extends StatelessWidget {
  const ModelOptions({
    required this.model,
    required this.vision,
    required this.thinking,
    required this.onVision,
    required this.onThinking,
    super.key,
  });

  final CatalogModel model;
  final bool vision;
  final bool thinking;
  final ValueChanged<bool> onVision;
  final ValueChanged<bool> onThinking;

  @override
  Widget build(BuildContext context) {
    final projector = model.projector;
    return Column(
      children: [
        if (projector != null)
          SwitchListTile(
            dense: true,
            contentPadding: const EdgeInsets.only(left: 72, right: 16),
            title: const Text('Screenshots (vision)'),
            subtitle: Text('Also downloads ${formatBytes(projector.bytes)}'),
            value: vision,
            onChanged: onVision,
          ),
        if (model.supportsThinking)
          SwitchListTile(
            dense: true,
            contentPadding: const EdgeInsets.only(left: 72, right: 16),
            title: const Text('Thinking mode'),
            subtitle: const Text(
              'Reasons before answering. Slower on a phone.',
            ),
            value: thinking,
            onChanged: onThinking,
          ),
      ],
    );
  }
}
