import 'dart:async';
import 'dart:convert';

import '../../../core/domain/app_failure.dart';

const _maxEventChars = 1 << 20;
const _maxStreamBytes = 16 << 20;

/// Turns a server-sent-events byte stream into one string per event, made of
/// its `data:` lines. Built from stream transformers rather than `async*` so
/// that cancelling takes effect immediately, even while the server is silent.
Stream<String> parseSseData(Stream<List<int>> bytes) => bytes
    .transform(_byteLimit())
    .transform(utf8.decoder)
    .transform(const LineSplitter())
    .transform(_eventAssembler());

/// Stops a broken server from growing buffers without end.
StreamTransformer<List<int>, List<int>> _byteLimit() {
  var total = 0;
  return StreamTransformer.fromHandlers(
    handleData: (chunk, sink) {
      total += chunk.length;
      if (total > _maxStreamBytes) {
        sink.addError(const AppFailure('The server sent too much data.'));
      } else {
        sink.add(chunk);
      }
    },
  );
}

StreamTransformer<String, String> _eventAssembler() {
  final data = <String>[];
  var length = 0;
  void flush(EventSink<String> sink) {
    if (data.isEmpty) return;
    sink.add(data.join('\n'));
    data.clear();
    length = 0;
  }

  return StreamTransformer.fromHandlers(
    handleData: (line, sink) {
      if (line.isEmpty) return flush(sink);
      // Comments (`:`) and other fields (`event:`, `id:`) are ignored.
      if (!line.startsWith('data:')) return;
      var value = line.substring(5);
      if (value.startsWith(' ')) value = value.substring(1);
      length += value.length;
      if (length > _maxEventChars) {
        sink.addError(const AppFailure('The server sent an oversized event.'));
        return;
      }
      data.add(value);
    },
    handleDone: (sink) {
      flush(sink);
      sink.close();
    },
  );
}
