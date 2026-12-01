import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../connection_notifier.dart';

class ConnectionStatusView extends ConsumerWidget {
  const ConnectionStatusView({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final colors = Theme.of(context).colorScheme;
    final child = switch (ref.watch(connectionProvider)) {
      ConnectionUntested() => const SizedBox.shrink(),
      ConnectionTesting() => const LinearProgressIndicator(),
      ConnectionOk(:final models) => Text(
        'Connected. ${models.length} model(s) available.',
        style: TextStyle(color: colors.primary),
      ),
      ConnectionFailed(:final message) => Text(
        message,
        style: TextStyle(color: colors.error),
      ),
    };
    return Padding(padding: const EdgeInsets.only(top: 8), child: child);
  }
}
