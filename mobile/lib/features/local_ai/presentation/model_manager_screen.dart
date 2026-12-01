import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/domain/format_bytes.dart';
import '../../../core/presentation/snack.dart';
import '../../settings/presentation/settings_providers.dart';
import '../../settings/domain/app_settings.dart';
import '../domain/model_catalog.dart';
import 'local_ai_providers.dart';
import 'widgets/add_model_dialog.dart';
import 'widgets/catalog_tile.dart';
import 'widgets/model_options.dart';

class ModelManagerScreen extends ConsumerWidget {
  const ModelManagerScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final state = ref.watch(modelManagerProvider);
    final notifier = ref.read(modelManagerProvider.notifier);
    final settings = ref.watch(settingsProvider);
    final catalog = ref.watch(catalogProvider);
    final installed = {for (final m in state.installed) m.file};
    final ram = state.ramBytes;
    final suggested = recommendedModel(catalog, ram);
    return Scaffold(
      appBar: AppBar(
        title: const Text('On-device models'),
        actions: [
          IconButton(
            tooltip: 'Add model',
            onPressed: () => showAddModelDialog(context),
            icon: const Icon(Icons.add),
          ),
        ],
      ),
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
          for (final model in catalog) ...[
            CatalogTile(
              model: model,
              fit: fitFor(model, ram),
              isDefault: model.file == suggested?.file,
              installed: installed.contains(model.file),
              progress: state.downloads[model.file],
              selected: settings.localModel == model.file,
              onDownload: () => notifier.start(model),
              onPause: () => notifier.pause(model.file),
              onDelete: () => _delete(context, ref, model, installed),
              onSelect: () => _update(
                context,
                ref,
                settings.copyWith(localModel: model.file),
              ),
            ),
            if (model.projector != null || model.supportsThinking)
              ModelOptions(
                model: model,
                vision:
                    state.visionWanted.contains(model.file) ||
                    state.projectors.contains(model.projectorFile),
                thinking: settings.thinkingModels.contains(model.file),
                onVision: (on) => notifier.setVision(model, on),
                onThinking: (on) => _update(
                  context,
                  ref,
                  settings.copyWith(
                    thinkingModels: {...settings.thinkingModels}
                      ..remove(model.file)
                      ..addAll(on ? [model.file] : const []),
                  ),
                ),
              ),
          ],
        ],
      ),
    );
  }

  Future<void> _delete(
    BuildContext context,
    WidgetRef ref,
    CatalogModel model,
    Set<String> installed,
  ) async {
    final settings = ref.read(settingsProvider);
    if (installed.contains(model.file)) {
      await ref.read(modelManagerProvider.notifier).delete(model.file);
    }
    if (model.custom) {
      await ref.read(customModelsProvider.notifier).remove(model.file);
    }
    if (settings.localModel == model.file && context.mounted) {
      await _update(context, ref, settings.copyWith(localModel: ''));
    }
  }

  Future<void> _update(
    BuildContext context,
    WidgetRef ref,
    AppSettings settings,
  ) => runReporting(
    context,
    () => ref.read(settingsProvider.notifier).update(settings),
  );
}
