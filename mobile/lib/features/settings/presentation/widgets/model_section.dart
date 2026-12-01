import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../../core/presentation/snack.dart';
import '../../domain/app_settings.dart';
import '../connection_notifier.dart';
import '../settings_providers.dart';
import 'temperature_slider.dart';

class ModelSection extends ConsumerStatefulWidget {
  const ModelSection({super.key});

  @override
  ConsumerState<ModelSection> createState() => _ModelSectionState();
}

class _ModelSectionState extends ConsumerState<ModelSection> {
  late final _model = TextEditingController(
    text: ref.read(settingsProvider).model,
  );

  @override
  void dispose() {
    _model.dispose();
    super.dispose();
  }

  void _persist(AppSettings Function(AppSettings) change) {
    final next = change(ref.read(settingsProvider));
    runReporting(
      context,
      () => ref.read(settingsProvider.notifier).update(next),
    );
  }

  @override
  Widget build(BuildContext context) {
    final status = ref.watch(connectionProvider);
    final models = status is ConnectionOk ? status.models : const <String>[];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        TextField(
          controller: _model,
          autocorrect: false,
          onChanged: (value) =>
              _persist((s) => s.copyWith(model: value.trim())),
          decoration: InputDecoration(
            labelText: 'Model',
            helperText: 'Empty uses the model the server has loaded.',
            suffixIcon: PopupMenuButton<String>(
              tooltip: 'Pick from server models',
              enabled: models.isNotEmpty,
              icon: const Icon(Icons.arrow_drop_down),
              onSelected: (value) {
                _model.text = value;
                _persist((s) => s.copyWith(model: value));
              },
              itemBuilder: (_) => [
                for (final id in models)
                  PopupMenuItem(value: id, child: Text(id)),
              ],
            ),
          ),
        ),
        const SizedBox(height: 16),
        TemperatureSlider(
          onChanged: (value) => _persist((s) => s.copyWith(temperature: value)),
        ),
      ],
    );
  }
}
