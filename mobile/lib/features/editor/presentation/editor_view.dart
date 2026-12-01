import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/navigation/home_tab.dart';
import '../../../core/presentation/snack.dart';
import '../../chat/domain/context_attachment.dart';
import '../../chat/presentation/chat_providers.dart';
import '../../workspace/domain/workspace_entry.dart';
import '../../workspace/presentation/workspace_providers.dart';
import 'editor_document.dart';
import 'editor_tabs.dart';
import 'widgets/code_pane.dart';
import 'widgets/tab_strip.dart';
import 'widgets/unsaved_dialog.dart';

class EditorView extends ConsumerStatefulWidget {
  const EditorView({
    required this.file,
    required this.initialText,
    required this.active,
    super.key,
  });

  final FileRef file;
  final String initialText;

  /// Only the visible tab takes part in back navigation.
  final bool active;

  @override
  ConsumerState<EditorView> createState() => _EditorViewState();
}

class _EditorViewState extends ConsumerState<EditorView> {
  late final _document = EditorDocument(widget.initialText);
  late final _tabs = ref.read(openTabsProvider.notifier);

  @override
  void initState() {
    super.initState();
    _document.isDirty.addListener(_reportDirty);
  }

  void _reportDirty() => _tabs.setDirty(widget.file, _document.isDirty.value);

  @override
  void dispose() {
    _document.isDirty.removeListener(_reportDirty);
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
    if (await _resolveUnsaved() && mounted) _tabs.close(widget.file);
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
    if (ref.read(openTabsProvider).dirty.any((file) => file != widget.file)) {
      showSnack(context, 'Save or close the other modified tabs first.');
      return;
    }
    ref.read(chatProvider.notifier).attach(attachment);
    ref.read(homeTabProvider.notifier).select(HomeTab.chat);
    Navigator.of(context).popUntil((route) => route.isFirst);
  }

  @override
  Widget build(BuildContext context) {
    final onlyTab = ref.watch(
      openTabsProvider.select((t) => t.files.length == 1),
    );
    return _scaffold(onlyTab);
  }

  Widget _scaffold(bool onlyTab) => ValueListenableBuilder<bool>(
    valueListenable: _document.isDirty,
    builder: (context, isDirty, pane) => PopScope(
      // Back closes one tab at a time unless this is the last, clean one.
      canPop: !widget.active || (!isDirty && onlyTab),
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop && widget.active) _leave();
      },
      child: Scaffold(
        appBar: AppBar(
          bottom: TabStrip(onCloseActive: _leave),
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
