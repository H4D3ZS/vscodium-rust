import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/domain/app_failure.dart';
import '../../workspace/domain/workspace_entry.dart';
import 'editor_providers.dart';
import 'editor_view.dart';

Future<void> openEditor(BuildContext context, FileRef file) => Navigator.of(
  context,
).push(MaterialPageRoute<void>(builder: (_) => EditorScreen(file: file)));

class EditorScreen extends ConsumerWidget {
  const EditorScreen({required this.file, super.key});

  final FileRef file;

  @override
  Widget build(BuildContext context, WidgetRef ref) => ref
      .watch(documentProvider(file))
      .when(
        data: (text) => EditorView(file: file, initialText: text),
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
