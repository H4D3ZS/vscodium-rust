import 'package:material_ui/material_ui.dart';

import 'widgets/appearance_section.dart';
import 'widgets/endpoint_section.dart';
import 'widgets/model_section.dart';

class SettingsScreen extends StatelessWidget {
  const SettingsScreen({super.key});

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('Settings')),
    // Not lazy: the sections must keep unsaved input while scrolled away.
    body: const SingleChildScrollView(
      padding: EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          EndpointSection(),
          Divider(height: 32),
          ModelSection(),
          Divider(height: 32),
          AppearanceSection(),
        ],
      ),
    ),
  );
}
