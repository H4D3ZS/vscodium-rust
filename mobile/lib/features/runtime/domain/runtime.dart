import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import '../../../core/domain/app_failure.dart';

/// Thrown when the platform cannot do what was asked.
class RuntimeUnsupported extends AppFailure {
  const RuntimeUnsupported(super.message);
}

class RuntimeCapabilities {
  const RuntimeCapabilities({
    this.terminal = false,
    this.git = false,
    this.run = false,
    this.staticPreview = false,
  });

  final bool terminal;
  final bool git;

  /// Can run python, node, C and dev servers.
  final bool run;

  /// Can show a project's `index.html` without running anything.
  final bool staticPreview;
}

/// A process attached to a pseudo-terminal.
abstract interface class RuntimeProcess {
  Stream<Uint8List> get output;

  /// Completes when the process exits.
  Future<int> get exitCode;

  void write(String data);

  void resize(int rows, int columns);

  void kill();
}

typedef BootstrapEvent = ({String message, double? fraction});

typedef CommandResult = ({int exitCode, String output});

/// A place where project code can run. Failures surface as `AppFailure`.
abstract class Runtime {
  const Runtime();

  String get name;

  RuntimeCapabilities get capabilities;

  /// False until [bootstrap] has installed the userland.
  Future<bool> isReady();

  /// Installs the userland, reporting progress.
  Stream<BootstrapEvent> bootstrap();

  /// Starts [command] in a shell, or an interactive shell when it is null.
  /// The shell's working directory is [project] (`''` is the projects root).
  Future<RuntimeProcess> start({
    required String project,
    String? command,
    int rows = 24,
    int columns = 80,
  });

  /// Runs [command] to completion and returns its combined output.
  Future<CommandResult> exec(String command, {String project = ''}) async {
    final process = await start(project: project, command: command);
    final output = StringBuffer();
    final reading = process.output
        .cast<List<int>>()
        .transform(const Utf8Decoder(allowMalformed: true))
        .forEach(output.write);
    final code = await process.exitCode;
    await reading;
    return (exitCode: code, output: output.toString());
  }
}
