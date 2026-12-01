import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:vscodium_mobile/features/runtime/domain/runtime.dart';

/// A process that prints [stdout] and exits with [code] once started.
class FakeProcess implements RuntimeProcess {
  FakeProcess({String stdout = '', int code = 0}) {
    _out.add(Uint8List.fromList(utf8.encode(stdout)));
    _out.close();
    _exit.complete(code);
  }

  final _out = StreamController<Uint8List>();
  final _exit = Completer<int>();
  final written = <String>[];
  bool killed = false;
  ({int rows, int columns})? size;

  @override
  Stream<Uint8List> get output => _out.stream;

  @override
  Future<int> get exitCode => _exit.future;

  @override
  void write(String data) => written.add(data);

  @override
  void resize(int rows, int columns) => size = (rows: rows, columns: columns);

  @override
  void kill() => killed = true;
}

/// A runtime that records each command and answers with [respond].
class FakeRuntime extends Runtime {
  FakeRuntime({
    this.capabilities = const RuntimeCapabilities(
      terminal: true,
      git: true,
      run: true,
    ),
    this.respond,
  });

  @override
  final RuntimeCapabilities capabilities;
  final CommandResult Function(String command)? respond;
  final commands = <({String project, String? command})>[];

  @override
  String get name => 'fake';

  @override
  Future<bool> isReady() async => true;

  @override
  Stream<BootstrapEvent> bootstrap() => const Stream.empty();

  @override
  Future<RuntimeProcess> start({
    required String project,
    String? command,
    int rows = 24,
    int columns = 80,
  }) async {
    commands.add((project: project, command: command));
    final result = respond?.call(command ?? '') ?? (exitCode: 0, output: '');
    return FakeProcess(stdout: result.output, code: result.exitCode);
  }
}
