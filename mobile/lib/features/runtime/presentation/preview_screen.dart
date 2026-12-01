import 'package:material_ui/material_ui.dart';
import 'package:webview_flutter/webview_flutter.dart';

/// Shows a dev server (`http://localhost:<port>`) or a local HTML file.
class PreviewScreen extends StatefulWidget {
  const PreviewScreen.server({required int port, super.key})
    : url = 'http://localhost:$port',
      filePath = null;

  const PreviewScreen.file({required String this.filePath, super.key})
    : url = null;

  final String? url;
  final String? filePath;

  static Future<void> open(BuildContext context, Widget screen) =>
      Navigator.of(context)
          .push(MaterialPageRoute<void>(builder: (_) => screen));

  @override
  State<PreviewScreen> createState() => _PreviewScreenState();
}

class _PreviewScreenState extends State<PreviewScreen> {
  late final WebViewController _controller;

  @override
  void initState() {
    super.initState();
    _controller = WebViewController()
      ..setJavaScriptMode(JavaScriptMode.unrestricted);
    final url = widget.url;
    if (url != null) {
      _controller.loadRequest(Uri.parse(url));
    } else {
      _controller.loadFile(widget.filePath!);
    }
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(
      title: Text(widget.url ?? 'Preview'),
      actions: [
        IconButton(
          tooltip: 'Reload',
          onPressed: _controller.reload,
          icon: const Icon(Icons.refresh),
        ),
      ],
    ),
    body: SafeArea(child: WebViewWidget(controller: _controller)),
  );
}
