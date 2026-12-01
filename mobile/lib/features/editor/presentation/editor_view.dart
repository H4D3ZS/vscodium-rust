import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/navigation/home_tab.dart';
import '../../../core/presentation/snack.dart';
import '../../chat/domain/context_attachment.dart';
import '../../chat/presentation/chat_providers.dart';
import '../../workspace/domain/workspace_entry.dart';
import '../../workspace/presentation/workspace_providers.dart';
import 'editor_document.dart';
import 'widgets/code_pane.dart';
import 'widgets/unsaved_dialog.dart';

class EditorView extends ConsumerStatefulWidget {
  const EditorView({required this.file, required this.initialText, super.key});

  final FileRef file;
  final String initialText;

  @override
  ConsumerState<EditorView> createState() => _EditorViewState();
}

class _EditorViewState extends ConsumerState<EditorView> {
  late final _document = EditorDocument(widget.initialText);

  @override
  void dispose() {
    _document.dispose();
    super.dispose();
  }

  Future<bool> _save() => runReporting(context, () async {
    final saved = _document.controller.codeLines;
    final text = _document.controller.text;
    await ref
        .read(workspaceRepositoryProvider)
        .writeFile(widget.file.project, widget.file.path, text);
    if (mounted) _document.markSaved(saved);
  });

  /// True once there are no unsaved changes that the user wants to keep.
  Future<bool> _resolveUnsaved() async {
    if (!_document.isDirty.value) return true;
    return switch (await showUnsavedDialog(context)) {
      UnsavedChoice.save => _save(),
      UnsavedChoice.discard => Future.value(true),
      null => Future.value(false),
    };
  }

  Future<void> _leave() async {
    if (await _resolveUnsaved() && mounted) Navigator.pop(context);
  }

  Future<void> _askAi() async {
    // Capture first: a discard must not change what the user chose to send.
    final selection = _document.controller.selectedText;
    final attachment = ContextAttachment.capped(
      name: widget.file.path,
      content: selection.isEmpty ? _document.controller.text : selection,
      isSelection: selection.isNotEmpty,
    );
    if (!await _resolveUnsaved() || !mounted) return;
    ref.read(chatProvider.notifier).attach(attachment);
    ref.read(homeTabProvider.notifier).select(HomeTab.chat);
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<bool>(
    valueListenable: _document.isDirty,
    builder: (context, isDirty, pane) => PopScope(
      canPop: !isDirty,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) _leave();
      },
      child: Scaffold(
        appBar: AppBar(
          title: Text('${isDirty ? '• ' : ''}${widget.file.path}'),
          actions: [
            IconButton(
              tooltip: 'Ask AI about this file or selection',
              onPressed: _askAi,
              icon: const Icon(Icons.auto_awesome_outlined),
            ),
            IconButton(
              tooltip: 'Save',
              onPressed: isDirty ? _save : null,
              icon: const Icon(Icons.save_outlined),
            ),
          ],
        ),
        body: pane,
      ),
    ),
    child: SafeArea(
      child: CodePane(
        controller: _document.controller,
        fileName: widget.file.path,
      ),
    ),
  );
}
