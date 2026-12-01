import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/domain/app_failure.dart';
import '../../workspace/domain/workspace_entry.dart';
import 'editor_providers.dart';
import 'editor_tabs.dart';
import 'editor_view.dart';

/// Opens [file] in a tab, showing the editor if it is not already up.
Future<void> openEditor(BuildContext context, FileRef file) async {
  final container = ProviderScope.containerOf(context);
  final tabs = container.read(openTabsProvider.notifier)..open(file);
  if (container.read(openTabsProvider).shown) return;
  tabs.setShown(true);
  final navigator = Navigator.of(context);
  await navigator.push(
    MaterialPageRoute<void>(builder: (_) => const EditorScreen()),
  );
  tabs.setShown(false);
}

class EditorScreen extends ConsumerWidget {
  const EditorScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    ref.listen(openTabsProvider.select((t) => t.files.isEmpty), (_, empty) {
      if (empty) Navigator.of(context).maybePop();
    });
    final tabs = ref.watch(openTabsProvider);
    return IndexedStack(
      index: tabs.active.clamp(
        0,
        tabs.files.isEmpty ? 0 : tabs.files.length - 1,
      ),
      children: [
        for (final (index, file) in tabs.files.indexed)
          _Tab(key: ValueKey(file), file: file, active: index == tabs.active),
      ],
    );
  }
}

class _Tab extends ConsumerWidget {
  const _Tab({required this.file, required this.active, super.key});

  final FileRef file;
  final bool active;

  @override
  Widget build(BuildContext context, WidgetRef ref) => ref
      .watch(documentProvider(file))
      .when(
        data: (text) =>
            EditorView(file: file, initialText: text, active: active),
        loading: () => Scaffold(
          appBar: AppBar(title: Text(file.path)),
          body: const Center(child: CircularProgressIndicator()),
        ),
        error: (error, _) => Scaffold(
          appBar: AppBar(title: Text(file.path)),
          body: Center(
            child: Padding(
              padding: const EdgeInsets.all(24),
              child: Text(describeError(error)),
            ),
          ),
        ),
      );
}
