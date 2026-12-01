import 'package:flutter/foundation.dart';
import 'package:re_editor/re_editor.dart';

/// Owns the editing controller and tracks unsaved changes.
class EditorDocument {
  EditorDocument(String text)
    : controller = CodeLineEditingController.fromText(
        text,
        // Keep the file's own line endings when it is saved.
        CodeLineOptions(
          lineBreak: text.contains('\r\n')
              ? TextLineBreak.crlf
              : TextLineBreak.lf,
        ),
      ) {
    _saved = controller.codeLines;
    controller.addListener(_refresh);
  }

  final CodeLineEditingController controller;
  final isDirty = ValueNotifier<bool>(false);
  late CodeLines _saved;

  void markSaved(CodeLines saved) {
    _saved = saved;
    _refresh();
  }

  // Also fires on cursor moves; unchanged lines compare by identity first.
  void _refresh() => isDirty.value =
      !identical(controller.codeLines, _saved) &&
      !controller.codeLines.equals(_saved);

  void dispose() {
    controller.removeListener(_refresh);
    controller.dispose();
    isDirty.dispose();
  }
}
