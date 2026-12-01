import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/domain/app_failure.dart';
import '../domain/run_plan.dart';
import 'runtime_providers.dart';
import 'terminal_session.dart';

class TerminalsState {
  const TerminalsState({this.sessions = const [], this.active = 0, this.error});

  final List<TerminalSession> sessions;
  final int active;
  final String? error;

  TerminalSession? get current =>
      sessions.isEmpty ? null : sessions[active.clamp(0, sessions.length - 1)];
}

/// Owns every terminal session so they keep running across tab switches.
class TerminalNotifier extends Notifier<TerminalsState> {
  int _nextId = 1;

  @override
  TerminalsState build() {
    ref.onDispose(() {
      for (final session in state.sessions) {
        session.dispose();
      }
    });
    return const TerminalsState();
  }

  Future<void> openShell({String project = ''}) =>
      _open(title: 'Shell', project: project);

  /// Runs [plan] in a new session named after [project].
  Future<void> run(String project, RunPlan plan) {
    final script = plan.script;
    if (script == null) {
      state = TerminalsState(
        sessions: state.sessions,
        active: state.active,
        error: plan.unsupportedReason ?? 'Nothing to run.',
      );
      return Future.value();
    }
    return _open(
      title: 'Run $project',
      project: project,
      command: script,
      previewPort: plan.previewPort,
    );
  }

  Future<void> _open({
    required String title,
    required String project,
    String? command,
    int? previewPort,
  }) async {
    try {
      final process = await ref
          .read(runtimeProvider)
          .start(project: project, command: command);
      final session = TerminalSession(
        id: _nextId++,
        title: title,
        process: process,
        previewPort: previewPort,
      );
      state = TerminalsState(
        sessions: [...state.sessions, session],
        active: state.sessions.length,
      );
    } catch (error) {
      state = TerminalsState(
        sessions: state.sessions,
        active: state.active,
        error: describeError(error),
      );
    }
  }

  void select(int index) => state = TerminalsState(
    sessions: state.sessions,
    active: index,
    error: state.error,
  );

  void close(int id) {
    final remaining = [
      for (final session in state.sessions)
        if (session.id != id) session,
    ];
    state.sessions.firstWhere((s) => s.id == id).dispose();
    state = TerminalsState(
      sessions: remaining,
      active: state.active.clamp(
        0,
        remaining.isEmpty ? 0 : remaining.length - 1,
      ),
    );
  }
}

final terminalProvider = NotifierProvider<TerminalNotifier, TerminalsState>(
  TerminalNotifier.new,
);
