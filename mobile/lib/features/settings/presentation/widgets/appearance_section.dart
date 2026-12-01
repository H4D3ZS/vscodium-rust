import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../../core/presentation/snack.dart';
import '../../domain/app_settings.dart';
import '../settings_providers.dart';

class AppearanceSection extends ConsumerWidget {
  const AppearanceSection({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final settings = ref.watch(settingsProvider);
    return SegmentedButton<ThemePreference>(
      segments: const [
        ButtonSegment(value: ThemePreference.system, label: Text('System')),
        ButtonSegment(value: ThemePreference.light, label: Text('Light')),
        ButtonSegment(value: ThemePreference.dark, label: Text('Dark')),
      ],
      selected: {settings.theme},
      onSelectionChanged: (selection) => runReporting(
        context,
        () => ref
            .read(settingsProvider.notifier)
            .update(settings.copyWith(theme: selection.first)),
      ),
    );
  }
}
