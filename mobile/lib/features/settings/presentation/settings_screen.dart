import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../domain/app_settings.dart';
import 'settings_providers.dart';
import 'widgets/appearance_section.dart';
import 'widgets/backend_section.dart';
import 'widgets/endpoint_section.dart';
import 'widgets/model_section.dart';

class SettingsScreen extends ConsumerWidget {
  const SettingsScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final remote = ref.watch(
      settingsProvider.select((s) => s.mode == BackendMode.remote),
    );
    return Scaffold(
      appBar: AppBar(title: const Text('Settings')),
      // Not lazy: the sections must keep unsaved input while scrolled away.
      body: SingleChildScrollView(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            const BackendSection(),
            const Divider(height: 32),
            // Offstage, not removed, so typed input survives a mode switch.
            Offstage(
              offstage: !remote,
              child: const Column(
                children: [EndpointSection(), Divider(height: 32)],
              ),
            ),
            const ModelSection(),
            const Divider(height: 32),
            const AppearanceSection(),
          ],
        ),
      ),
    );
  }
}
