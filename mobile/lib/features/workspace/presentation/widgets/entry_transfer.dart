import 'package:file_picker/file_picker.dart';
import 'package:material_ui/material_ui.dart';
import 'package:share_plus/share_plus.dart';

import '../../../../core/presentation/snack.dart';
import '../../domain/workspace_entry.dart';
import '../workspace_providers.dart';
import 'entry_actions.dart';

/// Delete, import and export: the flows that touch files outside the app.
class EntryTransfer {
  const EntryTransfer(this.actions);

  final EntryActions actions;

  Future<void> delete(BuildContext context, WorkspaceEntry entry) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text('Delete ${entry.name}?'),
        content: Text(
          entry.isDirectory
              ? 'The folder and everything in it will be removed.'
              : 'This cannot be undone.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Delete'),
          ),
        ],
      ),
    );
    if (confirmed != true || !context.mounted) return;
    final repository = actions.ref.read(workspaceRepositoryProvider);
    final done = await runReporting(
      context,
      () => repository.delete(actions.project, entry.path),
    );
    if (done) actions.ref.invalidate(entriesProvider(actions.project));
  }

  /// Copies a file chosen in the system picker into [parent].
  Future<void> import(BuildContext context, String parent) async {
    final picked = await FilePicker.pickFile();
    final path = picked?.path;
    if (path == null || !context.mounted) return;
    final repository = actions.ref.read(workspaceRepositoryProvider);
    final done = await runReporting(
      context,
      () => repository.importFile(actions.project, parent, path),
    );
    if (done) actions.ref.invalidate(entriesProvider(actions.project));
  }

  /// Hands a file to the system share sheet (Save to Files, other apps).
  Future<void> export(BuildContext context, WorkspaceEntry entry) async {
    final repository = actions.ref.read(workspaceRepositoryProvider);
    await runReporting(context, () async {
      final path = await repository.absolutePath(actions.project, entry.path);
      await SharePlus.instance.share(ShareParams(files: [XFile(path)]));
    });
  }
}
