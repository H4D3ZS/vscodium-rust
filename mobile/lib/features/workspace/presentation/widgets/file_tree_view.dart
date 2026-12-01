import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../../core/navigation/home_tab.dart';
import '../../../editor/presentation/editor_screen.dart';
import '../../../git/presentation/git_sheet.dart';
import '../../../runtime/presentation/run_project.dart';
import '../../domain/file_tree.dart';
import '../command_palette.dart';
import '../search_screen.dart';
import 'entry_transfer.dart';
import '../../domain/workspace_entry.dart';
import '../workspace_providers.dart';
import 'async_list.dart';
import 'entry_actions.dart';
import 'file_tree_tile.dart';

class FileTreeView extends ConsumerStatefulWidget {
  const FileTreeView({required this.project, super.key});

  final String project;

  @override
  ConsumerState<FileTreeView> createState() => _FileTreeViewState();
}

class _FileTreeViewState extends ConsumerState<FileTreeView> {
  final _expanded = <String>{};

  late final _actions = EntryActions(ref, widget.project);

  void _open(WorkspaceEntry entry) {
    if (entry.isDirectory) {
      setState(() {
        if (!_expanded.remove(entry.path)) _expanded.add(entry.path);
      });
    } else {
      openEditor(context, (project: widget.project, path: entry.path));
    }
  }

  @override
  Widget build(BuildContext context) {
    final entries = ref
        .watch(entriesProvider(widget.project))
        .whenData((all) => visibleTree(all, _expanded));
    final isVisibleTab = ref.watch(homeTabProvider) == HomeTab.workspace;
    final close = ref.read(openProjectProvider.notifier).close;
    // System back leaves the project, but only while this tab is showing.
    return PopScope(
      canPop: !isVisibleTab,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) close();
      },
      child: _scaffold(entries, close),
    );
  }

  Widget _scaffold(
    AsyncValue<List<WorkspaceEntry>> entries,
    VoidCallback close,
  ) {
    return Scaffold(
      appBar: AppBar(
        title: Text(widget.project),
        leading: BackButton(onPressed: close),
        actions: [
          IconButton(
            tooltip: 'Run',
            onPressed: () => runProject(context, ref, widget.project),
            icon: const Icon(Icons.play_arrow),
          ),
          IconButton(
            tooltip: 'Command palette',
            onPressed: () => showCommandPalette(context, ref, widget.project),
            icon: const Icon(Icons.keyboard_command_key),
          ),
          NewEntryButtons(actions: _actions, parent: ''),
          PopupMenuButton<void Function()>(
            tooltip: 'More',
            icon: const Icon(Icons.more_horiz),
            onSelected: (run) => run(),
            itemBuilder: (_) => [
              PopupMenuItem(
                value: () => EntryTransfer(_actions).import(context, ''),
                child: const Text('Import file'),
              ),
              PopupMenuItem(
                value: () => Navigator.of(context).push(
                  MaterialPageRoute<void>(
                    builder: (_) => SearchScreen(project: widget.project),
                  ),
                ),
                child: const Text('Search in files'),
              ),
              PopupMenuItem(
                value: () => showGitSheet(context, widget.project),
                child: const Text('Git'),
              ),
            ],
          ),
        ],
      ),
      body: AsyncList<WorkspaceEntry>(
        value: entries,
        emptyMessage: 'This project is empty.',
        itemBuilder: (context, entry) => FileTreeTile(
          entry: entry,
          isExpanded: _expanded.contains(entry.path),
          actions: _actions,
          onTap: () => _open(entry),
        ),
      ),
    );
  }
}
