import 'dart:async';
import 'dart:convert';
import 'dart:io';

/// A loopback HTTP server over a raw socket, so tests can see exactly what was
/// sent and when the client closes the connection.
class RawServer {
  RawServer._(this._server);

  static Future<RawServer> start({String? response, bool close = true}) async {
    final server = RawServer._(
      await ServerSocket.bind(InternetAddress.loopbackIPv4, 0),
    );
    server._server.listen((socket) {
      server._sockets.add(socket);
      final bytes = <int>[];
      socket.listen(
        (chunk) {
          bytes.addAll(chunk);
          final text = utf8.decode(bytes, allowMalformed: true);
          if (server._request.isCompleted || !_isComplete(text)) return;
          server._request.complete(text);
          if (response == null) return;
          socket.add(utf8.encode(response));
          if (close) socket.flush().then((_) => socket.close());
        },
        onDone: server._markDisconnected,
        onError: (Object _) => server._markDisconnected(),
      );
    });
    return server;
  }

  static bool _isComplete(String text) {
    final end = text.indexOf('\r\n\r\n');
    if (end < 0) return false;
    final length = RegExp(
      r'content-length: (\d+)',
      caseSensitive: false,
    ).firstMatch(text);
    if (length == null) return true;
    return utf8.encode(text.substring(end + 4)).length >= int.parse(length[1]!);
  }

  final ServerSocket _server;
  final _sockets = <Socket>[];
  final _request = Completer<String>();
  final _disconnected = Completer<void>();

  String get url => 'http://127.0.0.1:${_server.port}';
  Future<String> get request => _request.future;
  Future<void> get disconnected => _disconnected.future;

  void _markDisconnected() {
    if (!_disconnected.isCompleted) _disconnected.complete();
  }

  Future<void> stop() async {
    for (final socket in _sockets) {
      socket.destroy();
    }
    await _server.close();
  }
}

String sseResponse(List<String> events) =>
    'HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n'
    'Connection: close\r\n\r\n'
    '${events.map((event) => 'data: $event\n\n').join()}';

String jsonResponse(String status, String body) =>
    'HTTP/1.1 $status\r\nContent-Type: application/json\r\n'
    'Content-Length: ${utf8.encode(body).length}\r\n'
    'Connection: close\r\n\r\n$body';
