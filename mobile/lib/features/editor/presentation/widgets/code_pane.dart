import 'package:material_ui/material_ui.dart';
import 'package:re_editor/re_editor.dart';

import '../../../../core/theme/app_theme.dart';
import '../../../../core/theme/sdk_material_scope.dart';
import '../../data/highlight_theme.dart';
import '../../domain/code_language.dart';
import 'selection_toolbar.dart';

/// The code field with line numbers and syntax highlighting.
class CodePane extends StatefulWidget {
  const CodePane({required this.controller, required this.fileName, super.key});

  final CodeLineEditingController controller;
  final String fileName;

  @override
  State<CodePane> createState() => _CodePaneState();
}

class _CodePaneState extends State<CodePane> {
  // `CodeScrollController.dispose` leaves its scrollers alive, so own them.
  final _vertical = ScrollController();
  final _horizontal = ScrollController();
  late final _scroll = CodeScrollController(
    verticalScroller: _vertical,
    horizontalScroller: _horizontal,
  );
  final _toolbar = createSelectionToolbar();

  @override
  void dispose() {
    // The menu lives in the root overlay and would outlive this screen.
    _toolbar.hide(context);
    _scroll.dispose();
    _vertical.dispose();
    _horizontal.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return SdkMaterialScope(child: _editor(theme));
  }

  Widget _editor(ThemeData theme) {
    return CodeEditor(
      controller: widget.controller,
      scrollController: _scroll,
      toolbarController: _toolbar,
      wordWrap: false,
      style: CodeEditorStyle(
        fontSize: 14,
        fontFamily: monoFont,
        fontFamilyFallback: monoFallback,
        textColor: theme.colorScheme.onSurface,
        backgroundColor: theme.colorScheme.surface,
        codeTheme: highlightThemeFor(
          languageForFile(widget.fileName),
          dark: theme.brightness == Brightness.dark,
        ),
      ),
      indicatorBuilder: (context, editing, chunks, notifier) => Padding(
        padding: const EdgeInsets.symmetric(horizontal: 6),
        child: DefaultCodeLineNumber(controller: editing, notifier: notifier),
      ),
    );
  }
}
