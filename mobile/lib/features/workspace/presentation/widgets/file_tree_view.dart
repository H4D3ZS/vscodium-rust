import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../../core/navigation/home_tab.dart';
import '../../../editor/presentation/editor_screen.dart';
import '../../domain/file_tree.dart';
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
        actions: [NewEntryButtons(actions: _actions, parent: '')],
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
