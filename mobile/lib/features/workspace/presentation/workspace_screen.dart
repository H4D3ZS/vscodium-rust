import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'widgets/file_tree_view.dart';
import 'widgets/project_list_view.dart';
import 'workspace_providers.dart';

class WorkspaceScreen extends ConsumerWidget {
  const WorkspaceScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final project = ref.watch(openProjectProvider);
    return project == null
        ? const ProjectListView()
        : FileTreeView(project: project, key: ValueKey(project));
  }
}
