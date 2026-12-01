import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_pty/flutter_pty.dart';

import '../domain/runtime.dart';

/// A `flutter_pty` pseudo-terminal behind the [RuntimeProcess] interface.
class PtyProcess implements RuntimeProcess {
  PtyProcess._(this._pty);

  /// Matches `ProcessSpawner`.
  factory PtyProcess.spawn(
    String executable,
    List<String> arguments, {
    required Map<String, String> environment,
    required int rows,
    required int columns,
  }) => PtyProcess._(
    Pty.start(
      executable,
      arguments: arguments,
      environment: environment,
      rows: rows,
      columns: columns,
    ),
  );

  final Pty _pty;

  @override
  Stream<Uint8List> get output => _pty.output;

  @override
  Future<int> get exitCode => _pty.exitCode;

  @override
  void write(String data) => _pty.write(utf8.encode(data));

  @override
  void resize(int rows, int columns) => _pty.resize(rows, columns);

  @override
  void kill() => _pty.kill();
}
