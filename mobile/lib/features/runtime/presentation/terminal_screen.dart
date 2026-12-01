import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:xterm/xterm.dart';

import '../data/ios_runtime.dart';
import 'preview_screen.dart';
import 'runtime_providers.dart';
import 'terminal_notifier.dart';
import 'widgets/setup_panel.dart';

class TerminalScreen extends ConsumerWidget {
  const TerminalScreen({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final runtime = ref.watch(runtimeProvider);
    if (!runtime.capabilities.terminal) {
      return Scaffold(
        appBar: AppBar(title: const Text('Terminal')),
        body: const Center(child: Text(IosRuntime.message)),
      );
    }
    final ready = ref.watch(runtimeReadyProvider).value;
    final state = ref.watch(terminalProvider);
    final notifier = ref.read(terminalProvider.notifier);
    final current = state.current;
    return Scaffold(
      appBar: AppBar(
        title: const Text('Terminal'),
        actions: [
          if (current?.previewPort != null)
            IconButton(
              tooltip: 'Preview localhost:${current!.previewPort}',
              onPressed: () => PreviewScreen.open(
                context,
                PreviewScreen.server(port: current.previewPort!),
              ),
              icon: const Icon(Icons.open_in_browser),
            ),
          if (ready ?? false)
            IconButton(
              tooltip: 'New shell',
              onPressed: notifier.openShell,
              icon: const Icon(Icons.add),
            ),
        ],
        bottom: state.sessions.isEmpty
            ? null
            : PreferredSize(
                preferredSize: const Size.fromHeight(48),
                child: SizedBox(
                  height: 48,
                  child: _Tabs(state: state, notifier: notifier),
                ),
              ),
      ),
      body: SafeArea(
        child: ready == null
            ? const SizedBox.shrink()
            : !ready
            ? const SetupPanel()
            : state.sessions.isEmpty
            ? Center(child: Text(state.error ?? 'Tap + to open a shell.'))
            : IndexedStack(
                index: state.sessions.indexOf(current!),
                children: [
                  for (final session in state.sessions)
                    TerminalView(
                      session.terminal,
                      key: ValueKey(session.id),
                      autofocus: true,
                    ),
                ],
              ),
      ),
    );
  }
}

class _Tabs extends StatelessWidget {
  const _Tabs({required this.state, required this.notifier});

  final TerminalsState state;
  final TerminalNotifier notifier;

  @override
  Widget build(BuildContext context) => ListView(
    scrollDirection: Axis.horizontal,
    padding: const EdgeInsets.symmetric(horizontal: 8),
    children: [
      for (final (index, session) in state.sessions.indexed)
        Padding(
          padding: const EdgeInsets.only(right: 8),
          child: InputChip(
            label: Text(session.title),
            selected: session == state.current,
            onPressed: () => notifier.select(index),
            onDeleted: () => notifier.close(session.id),
          ),
        ),
    ],
  );
}
