import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../domain/app_settings.dart';
import '../settings_providers.dart';

/// Reports a value only when the drag ends, so dragging does not hit disk.
class TemperatureSlider extends ConsumerStatefulWidget {
  const TemperatureSlider({required this.onChanged, super.key});

  final ValueChanged<double> onChanged;

  @override
  ConsumerState<TemperatureSlider> createState() => _TemperatureSliderState();
}

class _TemperatureSliderState extends ConsumerState<TemperatureSlider> {
  double? _dragging;

  @override
  Widget build(BuildContext context) {
    final saved = ref.watch(settingsProvider.select((s) => s.temperature));
    final value = _dragging ?? saved;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text('Temperature: ${value.toStringAsFixed(1)}'),
        Slider(
          value: value,
          max: AppSettings.maxTemperature,
          divisions: 20,
          onChanged: (next) => setState(() => _dragging = next),
          onChangeEnd: (next) {
            setState(() => _dragging = null);
            widget.onChanged(next);
          },
        ),
      ],
    );
  }
}
