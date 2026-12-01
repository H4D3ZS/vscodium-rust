import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/navigation/home_tab.dart';
import '../../../core/presentation/snack.dart';
import '../../workspace/presentation/workspace_providers.dart';
import '../data/ios_runtime.dart';
import '../domain/project_type.dart';
import '../domain/run_plan.dart';
import 'preview_screen.dart';
import 'runtime_providers.dart';
import 'terminal_notifier.dart';

/// The Run button: detect the project type, then run it in the terminal, or
/// preview its static page where there is no runtime.
Future<void> runProject(
  BuildContext context,
  WidgetRef ref,
  String project,
) async {
  final repository = ref.read(workspaceRepositoryProvider);
  final runtime = ref.read(runtimeProvider);
  final entries = await repository.listEntries(project);
  final paths = [for (final e in entries) e.path];
  final type = detectProjectType(paths);
  final plan = planRun(
    type,
    paths,
    manifest: await _manifest(ref, project, type),
  );
  if (!runtime.capabilities.run) {
    final page = plan.staticEntry;
    if (page == null || !runtime.capabilities.staticPreview) {
      if (context.mounted) showSnack(context, IosRuntime.message);
      return;
    }
    final path = await repository.absolutePath(project, page);
    if (context.mounted) {
      await PreviewScreen.open(context, PreviewScreen.file(filePath: path));
    }
    return;
  }
  if (!(await runtime.isReady())) {
    ref.read(homeTabProvider.notifier).select(HomeTab.terminal);
    return;
  }
  await ref.read(terminalProvider.notifier).run(project, plan);
  ref.read(homeTabProvider.notifier).select(HomeTab.terminal);
}

Future<String> _manifest(
  WidgetRef ref,
  String project,
  ProjectType type,
) async {
  final file = switch (type) {
    ProjectType.node => 'package.json',
    ProjectType.python => 'requirements.txt',
    _ => null,
  };
  if (file == null) return '';
  try {
    return await ref.read(workspaceRepositoryProvider).readFile(project, file);
  } catch (_) {
    return '';
  }
}
