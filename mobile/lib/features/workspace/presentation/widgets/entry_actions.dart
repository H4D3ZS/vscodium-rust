import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../../core/presentation/snack.dart';
import '../../../../core/presentation/text_prompt_dialog.dart';
import '../../domain/workspace_entry.dart';
import '../../domain/workspace_repository.dart';
import '../workspace_providers.dart';

/// Create and rename flows: prompt, run, report, then refresh the tree.
class EntryActions {
  const EntryActions(this._ref, this._project);

  final WidgetRef _ref;
  final String _project;

  Future<void> createFile(BuildContext context, String parent) => _prompt(
    context,
    'New file',
    (repo, name) => repo.createFile(_project, parent, name),
  );

  Future<void> createFolder(BuildContext context, String parent) => _prompt(
    context,
    'New folder',
    (repo, name) => repo.createDirectory(_project, parent, name),
  );

  Future<void> rename(BuildContext context, WorkspaceEntry entry) => _prompt(
    context,
    'Rename',
    (repo, name) => repo.rename(_project, entry.path, name),
    initialValue: entry.name,
  );

  Future<void> _prompt(
    BuildContext context,
    String title,
    Future<void> Function(WorkspaceRepository repo, String name) run, {
    String initialValue = '',
  }) async {
    final repository = _ref.read(workspaceRepositoryProvider);
    final name = await showTextPrompt(
      context,
      title: title,
      initialValue: initialValue,
      confirmLabel: initialValue.isEmpty ? 'Create' : 'Rename',
    );
    if (name == null || !context.mounted) return;
    final done = await runReporting(context, () => run(repository, name));
    if (done && _ref.context.mounted) {
      _ref.invalidate(entriesProvider(_project));
    }
  }
}

class NewEntryButtons extends StatelessWidget {
  const NewEntryButtons({
    required this.actions,
    required this.parent,
    super.key,
  });

  final EntryActions actions;
  final String parent;

  @override
  Widget build(BuildContext context) => Row(
    mainAxisSize: MainAxisSize.min,
    children: [
      IconButton(
        tooltip: 'New file',
        onPressed: () => actions.createFile(context, parent),
        icon: const Icon(Icons.note_add_outlined),
      ),
      IconButton(
        tooltip: 'New folder',
        onPressed: () => actions.createFolder(context, parent),
        icon: const Icon(Icons.create_new_folder_outlined),
      ),
    ],
  );
}
