import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../../core/presentation/snack.dart';
import '../../../local_ai/presentation/model_manager_screen.dart';
import '../../domain/app_settings.dart';
import '../settings_providers.dart';

/// Chooses between a remote server and the model on this device.
class BackendSection extends ConsumerWidget {
  const BackendSection({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final settings = ref.watch(settingsProvider);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SegmentedButton<BackendMode>(
          segments: const [
            ButtonSegment(
              value: BackendMode.onDevice,
              label: Text('On-device'),
              icon: Icon(Icons.phone_android),
            ),
            ButtonSegment(
              value: BackendMode.remote,
              label: Text('Remote endpoint'),
              icon: Icon(Icons.dns_outlined),
            ),
          ],
          selected: {settings.mode},
          onSelectionChanged: (selection) => runReporting(
            context,
            () => ref
                .read(settingsProvider.notifier)
                .update(settings.copyWith(mode: selection.first)),
          ),
        ),
        if (settings.mode == BackendMode.onDevice) ...[
          const SizedBox(height: 8),
          ListTile(
            contentPadding: EdgeInsets.zero,
            title: Text(
              settings.localModel.isEmpty
                  ? 'No model selected'
                  : settings.localModel,
            ),
            subtitle: const Text('Download and manage models'),
            trailing: const Icon(Icons.chevron_right),
            onTap: () => Navigator.of(context).push(
              MaterialPageRoute<void>(
                builder: (_) => const ModelManagerScreen(),
              ),
            ),
          ),
        ],
      ],
    );
  }
}
