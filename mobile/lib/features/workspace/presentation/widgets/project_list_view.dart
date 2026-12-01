import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../../core/presentation/snack.dart';
import '../../../../core/presentation/text_prompt_dialog.dart';
import '../../../git/presentation/git_sheet.dart';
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

  Future<void> _clone(BuildContext context, WidgetRef ref) async {
    final url = await showTextPrompt(
      context,
      title: 'Repository URL',
      confirmLabel: 'Clone',
    );
    if (url == null || url.trim().isEmpty || !context.mounted) return;
    final name = url.trim().split('/').last.replaceAll(RegExp(r'\.git$'), '');
    showSnack(context, 'Cloning $name…');
    final git = ref.read(gitServiceProvider);
    final done = await runReporting(context, () => git.clone(url.trim(), name));
    if (done) ref.invalidate(projectsProvider);
    if (done && context.mounted) showSnack(context, 'Cloned $name.');
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) => Scaffold(
    appBar: AppBar(
      title: const Text('Projects'),
      actions: [
        // Without git (iOS) the button explains instead of failing later.
        IconButton(
          tooltip: 'Clone repository',
          onPressed: () => ref.read(gitServiceProvider).isAvailable
              ? _clone(context, ref)
              : showSnack(context, 'Git is not available on iOS yet.'),
          icon: const Icon(Icons.cloud_download_outlined),
        ),
      ],
    ),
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
