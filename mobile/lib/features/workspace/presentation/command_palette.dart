import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/navigation/home_tab.dart';
import '../../editor/presentation/editor_screen.dart';
import '../../git/presentation/git_sheet.dart';
import '../../runtime/presentation/run_project.dart';
import '../../runtime/presentation/terminal_notifier.dart';
import '../domain/palette.dart';
import 'search_screen.dart';
import 'workspace_providers.dart';

/// Quick open for files plus the app's main actions, filtered as you type.
Future<void> showCommandPalette(
  BuildContext context,
  WidgetRef ref,
  String project,
) async {
  final entries = await ref
      .read(workspaceRepositoryProvider)
      .listEntries(project);
  if (!context.mounted) return;
  void goTo(HomeTab tab) => ref.read(homeTabProvider.notifier).select(tab);
  final items = [
    PaletteItem(
      title: 'Run project',
      run: () => runProject(context, ref, project),
    ),
    PaletteItem(
      title: 'Search in files',
      run: () => Navigator.of(context).push(
        MaterialPageRoute<void>(builder: (_) => SearchScreen(project: project)),
      ),
    ),
    PaletteItem(title: 'Git', run: () => showGitSheet(context, project)),
    PaletteItem(
      title: 'New terminal',
      run: () {
        ref.read(terminalProvider.notifier).openShell(project: project);
        goTo(HomeTab.terminal);
      },
    ),
    PaletteItem(title: 'Go to Chat', run: () => goTo(HomeTab.chat)),
    PaletteItem(title: 'Go to Settings', run: () => goTo(HomeTab.settings)),
    for (final entry in entries)
      if (!entry.isDirectory)
        PaletteItem(
          title: entry.name,
          subtitle: entry.path,
          run: () => openEditor(context, (project: project, path: entry.path)),
        ),
  ];
  await showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    builder: (_) => _Palette(items: items),
  );
}

class _Palette extends StatefulWidget {
  const _Palette({required this.items});

  final List<PaletteItem> items;

  @override
  State<_Palette> createState() => _PaletteState();
}

class _PaletteState extends State<_Palette> {
  String _query = '';

  @override
  Widget build(BuildContext context) {
    final shown = filterPalette(widget.items, _query);
    return Padding(
      padding: EdgeInsets.only(
        bottom: MediaQuery.of(context).viewInsets.bottom,
      ),
      child: SizedBox(
        height: MediaQuery.of(context).size.height * 0.6,
        child: Column(
          children: [
            Padding(
              padding: const EdgeInsets.all(12),
              child: TextField(
                autofocus: true,
                decoration: const InputDecoration(
                  hintText: 'Type a command or file name',
                  prefixIcon: Icon(Icons.search),
                ),
                onChanged: (value) => setState(() => _query = value),
              ),
            ),
            Expanded(
              child: ListView(
                children: [
                  for (final item in shown)
                    ListTile(
                      dense: true,
                      title: Text(item.title),
                      subtitle: item.subtitle == null
                          ? null
                          : Text(item.subtitle!),
                      onTap: () {
                        Navigator.pop(context);
                        item.run();
                      },
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
