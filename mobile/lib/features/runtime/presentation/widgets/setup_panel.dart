import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../../core/domain/app_failure.dart';
import '../runtime_providers.dart';

/// Installs the Linux userland and shows progress. The download is about
/// 4 MB; packages such as python are installed later, when first needed.
class SetupPanel extends ConsumerStatefulWidget {
  const SetupPanel({super.key});

  @override
  ConsumerState<SetupPanel> createState() => _SetupPanelState();
}

class _SetupPanelState extends ConsumerState<SetupPanel> {
  String? _message;
  double? _fraction;
  String? _error;
  bool _running = false;

  Future<void> _install() async {
    setState(() {
      _running = true;
      _error = null;
    });
    try {
      await for (final event in ref.read(runtimeProvider).bootstrap()) {
        if (!mounted) return;
        setState(() {
          _message = event.message;
          _fraction = event.fraction;
        });
      }
      ref.invalidate(runtimeReadyProvider);
    } catch (error) {
      if (mounted) setState(() => _error = describeError(error));
    } finally {
      if (mounted) setState(() => _running = false);
    }
  }

  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: const EdgeInsets.all(24),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          const Text(
            'The terminal needs a small Linux environment (Alpine, about '
            '4 MB). Python, Node, clang and git are added when you first '
            'run something that needs them.',
            textAlign: TextAlign.center,
          ),
          const SizedBox(height: 16),
          if (_running) ...[
            LinearProgressIndicator(value: _fraction),
            Text(_message ?? ''),
          ] else
            FilledButton(
              onPressed: _install,
              child: const Text('Set up Linux environment'),
            ),
          if (_error != null) Text(_error!),
        ],
      ),
    ),
  );
}
