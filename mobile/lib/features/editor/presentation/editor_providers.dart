import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../workspace/domain/workspace_entry.dart';
import '../../workspace/presentation/workspace_providers.dart';

/// The file as it was on disk when the editor opened.
final documentProvider = FutureProvider.autoDispose.family<String, FileRef>(
  (ref, file) =>
      ref.watch(workspaceRepositoryProvider).readFile(file.project, file.path),
);
