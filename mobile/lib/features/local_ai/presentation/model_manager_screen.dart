import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/domain/format_bytes.dart';
import '../../../core/presentation/snack.dart';
import '../../settings/presentation/settings_providers.dart';
import '../domain/model_catalog.dart';
import 'local_ai_providers.dart';
import 'widgets/catalog_tile.dart';

class ModelManagerScreen extends ConsumerWidget {
  const ModelManagerScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final state = ref.watch(modelManagerProvider);
    final notifier = ref.read(modelManagerProvider.notifier);
    final selected = ref.watch(settingsProvider.select((s) => s.localModel));
    final installed = {for (final m in state.installed) m.file};
    final ram = state.ramBytes;
    return Scaffold(
      appBar: AppBar(title: const Text('On-device models')),
      body: ListView(
        children: [
          ListTile(
            title: Text(
              ram == null
                  ? 'Device memory unknown'
                  : 'Device memory: ${formatBytes(ram)}',
            ),
            subtitle: Text('Models use ${formatBytes(state.usedBytes)}'),
          ),
          if (state.error != null)
            ListTile(
              leading: const Icon(Icons.error_outline),
              title: Text(state.error!),
            ),
          for (final model in modelCatalog)
            CatalogTile(
              model: model,
              fit: fitFor(model, ram),
              installed: installed.contains(model.file),
              progress: state.downloads[model.file],
              selected: selected == model.file,
              onDownload: () => notifier.start(model),
              onPause: () => notifier.pause(model.file),
              onDelete: () async {
                await notifier.delete(model.file);
                if (selected == model.file && context.mounted) {
                  await _select(context, ref, '');
                }
              },
              onSelect: () => _select(context, ref, model.file),
            ),
        ],
      ),
    );
  }

  Future<void> _select(BuildContext context, WidgetRef ref, String file) =>
      runReporting(
        context,
        () => ref
            .read(settingsProvider.notifier)
            .update(ref.read(settingsProvider).copyWith(localModel: file)),
      );
}
