import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../../core/presentation/snack.dart';
import '../../../../core/presentation/text_prompt_dialog.dart';
import '../workspace_providers.dart';
import 'async_list.dart';

class ProjectListView extends ConsumerWidget {
  const ProjectListView({super.key});

  Future<void> _create(BuildContext context, WidgetRef ref) async {
    final name = await showTextPrompt(context, title: 'New project');
    if (name == null || !context.mounted) return;
    final repository = ref.read(workspaceRepositoryProvider);
    final created = await runReporting(
      context,
      () => repository.createProject(name),
    );
    if (!created || !context.mounted) return;
    ref.invalidate(projectsProvider);
    ref.read(openProjectProvider.notifier).open(name.trim());
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) => Scaffold(
    appBar: AppBar(title: const Text('Projects')),
    floatingActionButton: FloatingActionButton(
      heroTag: 'new-project',
      tooltip: 'New project',
      onPressed: () => _create(context, ref),
      child: const Icon(Icons.create_new_folder_outlined),
    ),
    body: AsyncList<String>(
      value: ref.watch(projectsProvider),
      emptyMessage: 'No projects yet. Create one to start.',
      itemBuilder: (context, project) => ListTile(
        leading: const Icon(Icons.folder_special_outlined),
        title: Text(project),
        onTap: () => ref.read(openProjectProvider.notifier).open(project),
      ),
    ),
  );
}
