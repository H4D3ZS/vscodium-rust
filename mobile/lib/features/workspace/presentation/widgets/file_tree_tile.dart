import 'package:material_ui/material_ui.dart';

import '../../domain/workspace_entry.dart';
import 'entry_actions.dart';
import 'entry_transfer.dart';

enum _MenuChoice { rename, delete, export, newFile, newFolder, import }

class FileTreeTile extends StatelessWidget {
  const FileTreeTile({
    required this.entry,
    required this.isExpanded,
    required this.actions,
    required this.onTap,
    super.key,
  });

  final WorkspaceEntry entry;
  final bool isExpanded;
  final EntryActions actions;
  final VoidCallback onTap;

  IconData get _icon {
    if (!entry.isDirectory) return Icons.insert_drive_file_outlined;
    return isExpanded ? Icons.folder_open : Icons.folder;
  }

  void _select(BuildContext context, _MenuChoice choice) {
    final transfer = EntryTransfer(actions);
    switch (choice) {
      case _MenuChoice.rename:
        actions.rename(context, entry);
      case _MenuChoice.delete:
        transfer.delete(context, entry);
      case _MenuChoice.export:
        transfer.export(context, entry);
      case _MenuChoice.import:
        transfer.import(context, entry.path);
      case _MenuChoice.newFile:
        actions.createFile(context, entry.path);
      case _MenuChoice.newFolder:
        actions.createFolder(context, entry.path);
    }
  }

  @override
  Widget build(BuildContext context) => ListTile(
    dense: true,
    contentPadding: EdgeInsets.only(left: 16.0 + entry.depth * 20, right: 4),
    leading: Icon(_icon, size: 20),
    title: Text(entry.name, overflow: TextOverflow.ellipsis),
    onTap: onTap,
    trailing: PopupMenuButton<_MenuChoice>(
      onSelected: (choice) => _select(context, choice),
      itemBuilder: (_) => [
        const PopupMenuItem(value: _MenuChoice.rename, child: Text('Rename')),
        const PopupMenuItem(value: _MenuChoice.delete, child: Text('Delete')),
        if (entry.isDirectory) ...const [
          PopupMenuItem(value: _MenuChoice.newFile, child: Text('New file')),
          PopupMenuItem(
            value: _MenuChoice.newFolder,
            child: Text('New folder'),
          ),
          PopupMenuItem(value: _MenuChoice.import, child: Text('Import file')),
        ] else
          const PopupMenuItem(value: _MenuChoice.export, child: Text('Export')),
      ],
    ),
  );
}
