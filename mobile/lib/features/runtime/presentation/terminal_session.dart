import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:xterm/xterm.dart';

import '../domain/runtime.dart';

/// One terminal tab: an xterm screen wired to a runtime process.
class TerminalSession {
  TerminalSession({
    required this.id,
    required this.title,
    required this.process,
    this.previewPort,
  }) {
    terminal.onOutput = process.write;
    terminal.onResize = (width, height, _, _) => process.resize(height, width);
    _output = process.output
        .cast<List<int>>()
        .transform(const Utf8Decoder(allowMalformed: true))
        .listen(terminal.write);
    process.exitCode.then((code) {
      if (_disposed) return;
      exitCode.value = code;
      terminal.write('\r\n[process exited with code $code]\r\n');
    });
  }

  final int id;
  final String title;
  final RuntimeProcess process;

  /// A dev server this session is expected to serve, for the preview button.
  final int? previewPort;

  final terminal = Terminal(maxLines: 5000);
  final exitCode = ValueNotifier<int?>(null);
  late final StreamSubscription<String> _output;
  bool _disposed = false;

  void dispose() {
    _disposed = true;
    _output.cancel();
    process.kill();
    exitCode.dispose();
  }
}
