import 'package:material_ui/material_ui.dart';

class EndpointFields extends StatelessWidget {
  const EndpointFields({
    required this.url,
    required this.token,
    required this.onUrlEdited,
    required this.onTokenEdited,
    super.key,
  });

  final TextEditingController url;
  final TextEditingController token;
  final VoidCallback onUrlEdited;
  final VoidCallback onTokenEdited;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      TextField(
        controller: url,
        keyboardType: TextInputType.url,
        autocorrect: false,
        onChanged: (_) => onUrlEdited(),
        decoration: const InputDecoration(
          labelText: 'Endpoint URL',
          hintText: 'http://192.168.1.20:1234',
          helperText:
              'LM Studio (1234), llama-server (8080), Kortex (1536) or '
              'Akashic (8891). The server must listen on your LAN, not only '
              'on 127.0.0.1.',
          helperMaxLines: 4,
        ),
      ),
      const SizedBox(height: 16),
      TextField(
        controller: token,
        obscureText: true,
        autocorrect: false,
        enableSuggestions: false,
        onChanged: (_) => onTokenEdited(),
        decoration: const InputDecoration(
          labelText: 'Bearer token (optional)',
          helperText:
              'Kept in secure storage. Over plain http it crosses the network '
              'unencrypted.',
          helperMaxLines: 3,
        ),
      ),
    ],
  );
}
