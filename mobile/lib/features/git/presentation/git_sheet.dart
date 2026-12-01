import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/domain/app_failure.dart';
import '../../../core/presentation/text_prompt_dialog.dart';
import '../../runtime/presentation/runtime_providers.dart';
import '../domain/git_service.dart';

final gitServiceProvider = Provider<GitService>(
  (ref) => GitService(ref.watch(runtimeProvider)),
);

Future<void> showGitSheet(BuildContext context, String project) =>
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      builder: (_) => GitSheet(project: project),
    );

/// Status, commit, push and pull for one project.
class GitSheet extends ConsumerStatefulWidget {
  const GitSheet({required this.project, super.key});

  final String project;

  @override
  ConsumerState<GitSheet> createState() => _GitSheetState();
}

class _GitSheetState extends ConsumerState<GitSheet> {
  String _output = '';
  bool _busy = false;

  GitService get _git => ref.read(gitServiceProvider);

  @override
  void initState() {
    super.initState();
    if (_git.isAvailable) _run(() => _git.status(widget.project));
  }

  Future<void> _run(Future<String> Function() action) async {
    setState(() => _busy = true);
    try {
      final text = await action();
      if (mounted) setState(() => _output = text);
    } catch (error) {
      if (mounted) setState(() => _output = describeError(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _commit() async {
    final message = await showTextPrompt(
      context,
      title: 'Commit message',
      confirmLabel: 'Commit',
    );
    if (message != null) _run(() => _git.commit(widget.project, message));
  }

  @override
  Widget build(BuildContext context) {
    if (!_git.isAvailable) {
      return const Padding(
        padding: EdgeInsets.all(24),
        child: Text('Git is not available on iOS yet.'),
      );
    }
    return Padding(
      padding: EdgeInsets.fromLTRB(
        16,
        16,
        16,
        16 + MediaQuery.of(context).viewInsets.bottom,
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (_busy) const LinearProgressIndicator(),
          Flexible(
            child: SingleChildScrollView(
              child: SelectableText(
                _output,
                style: const TextStyle(fontFamily: 'monospace'),
              ),
            ),
          ),
          Wrap(
            spacing: 8,
            children: [
              OutlinedButton(
                onPressed: _busy
                    ? null
                    : () => _run(() => _git.status(widget.project)),
                child: const Text('Status'),
              ),
              OutlinedButton(
                onPressed: _busy ? null : _commit,
                child: const Text('Commit all'),
              ),
              OutlinedButton(
                onPressed: _busy
                    ? null
                    : () => _run(() => _git.pull(widget.project)),
                child: const Text('Pull'),
              ),
              OutlinedButton(
                onPressed: _busy
                    ? null
                    : () => _run(() => _git.push(widget.project)),
                child: const Text('Push'),
              ),
            ],
          ),
        ],
      ),
    );
  }
}
