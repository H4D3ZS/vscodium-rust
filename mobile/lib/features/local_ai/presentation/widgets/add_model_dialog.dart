import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../../core/presentation/snack.dart';
import '../local_ai_providers.dart';

/// Adds a model by Hugging Face repo and file, or by direct https link.
Future<void> showAddModelDialog(BuildContext context) =>
    showDialog<void>(context: context, builder: (_) => const _AddModelDialog());

class _AddModelDialog extends ConsumerStatefulWidget {
  const _AddModelDialog();

  @override
  ConsumerState<_AddModelDialog> createState() => _AddModelDialogState();
}

class _AddModelDialogState extends ConsumerState<_AddModelDialog> {
  final _first = TextEditingController();
  final _second = TextEditingController();
  final _hash = TextEditingController();
  bool _hub = true;
  bool _busy = false;

  @override
  void dispose() {
    _first.dispose();
    _second.dispose();
    _hash.dispose();
    super.dispose();
  }

  Future<void> _add() async {
    setState(() => _busy = true);
    final models = ref.read(customModelsProvider.notifier);
    final added = await runReporting(
      context,
      () => _hub
          ? models.addFromHub(_first.text, _second.text)
          : models.addFromUrl(_first.text, sha256: _hash.text),
    );
    if (!mounted) return;
    if (added) {
      Navigator.pop(context);
    } else {
      setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Text('Add model'),
    content: SingleChildScrollView(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          SegmentedButton<bool>(
            segments: const [
              ButtonSegment(value: true, label: Text('Hugging Face')),
              ButtonSegment(value: false, label: Text('Link')),
            ],
            selected: {_hub},
            onSelectionChanged: (value) => setState(() => _hub = value.first),
          ),
          TextField(
            controller: _first,
            autocorrect: false,
            decoration: InputDecoration(
              labelText: _hub
                  ? 'Repo (owner/name)'
                  : 'https:// link to a .gguf',
            ),
          ),
          if (_hub)
            TextField(
              controller: _second,
              autocorrect: false,
              decoration: const InputDecoration(labelText: 'File (.gguf)'),
            )
          else
            TextField(
              controller: _hash,
              autocorrect: false,
              decoration: const InputDecoration(
                labelText: 'sha256 (optional)',
                helperText: 'Without one the model is shown as unverified.',
              ),
            ),
        ],
      ),
    ),
    actions: [
      TextButton(
        onPressed: _busy ? null : () => Navigator.pop(context),
        child: const Text('Cancel'),
      ),
      FilledButton(
        onPressed: _busy ? null : _add,
        child: Text(_busy ? 'Checking…' : 'Add'),
      ),
    ],
  );
}
