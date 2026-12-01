import 'package:material_ui/material_ui.dart';
import 'package:re_editor/re_editor.dart';

/// `re_editor` ships no touch menu, so this provides cut, copy and paste.
SelectionToolbarController createSelectionToolbar() =>
    MobileSelectionToolbarController(
      builder:
          ({
            required context,
            required anchors,
            required controller,
            required onDismiss,
            required onRefresh,
          }) {
            ContextMenuButtonItem item(
              ContextMenuButtonType type,
              VoidCallback action,
            ) => ContextMenuButtonItem(
              type: type,
              onPressed: () {
                action();
                onDismiss();
              },
            );
            final hasSelection = !controller.selection.isCollapsed;
            return AdaptiveTextSelectionToolbar.buttonItems(
              anchors: anchors,
              buttonItems: [
                if (hasSelection) ...[
                  item(ContextMenuButtonType.cut, controller.cut),
                  item(ContextMenuButtonType.copy, controller.copy),
                ],
                item(ContextMenuButtonType.paste, controller.paste),
                ContextMenuButtonItem(
                  type: ContextMenuButtonType.selectAll,
                  onPressed: () {
                    controller.selectAll();
                    onRefresh();
                  },
                ),
              ],
            );
          },
    );
