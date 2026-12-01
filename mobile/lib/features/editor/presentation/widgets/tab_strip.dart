import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../editor_tabs.dart';

/// The row of open files under the editor's app bar.
class TabStrip extends ConsumerWidget implements PreferredSizeWidget {
  const TabStrip({required this.onCloseActive, super.key});

  /// Closes the active tab after asking about its unsaved changes.
  final VoidCallback onCloseActive;

  @override
  Size get preferredSize => const Size.fromHeight(48);

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final tabs = ref.watch(openTabsProvider);
    return SizedBox.fromSize(
      size: preferredSize,
      child: ListView(
        scrollDirection: Axis.horizontal,
        padding: const EdgeInsets.symmetric(horizontal: 8),
        children: [
          for (final (index, file) in tabs.files.indexed)
            Padding(
              padding: const EdgeInsets.only(right: 8),
              child: InputChip(
                label: Text(
                  '${tabs.dirty.contains(file) ? '• ' : ''}'
                  '${file.path.split('/').last}',
                ),
                selected: index == tabs.active,
                onPressed: () =>
                    ref.read(openTabsProvider.notifier).select(index),
                onDeleted: () {
                  final notifier = ref.read(openTabsProvider.notifier);
                  if (index == tabs.active) {
                    onCloseActive();
                  } else if (tabs.dirty.contains(file)) {
                    notifier.select(
                      index,
                    ); // Close it from there, after saving.
                  } else {
                    notifier.close(file);
                  }
                },
              ),
            ),
        ],
      ),
    );
  }
}
