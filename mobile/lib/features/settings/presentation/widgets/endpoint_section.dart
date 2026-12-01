import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../../core/domain/endpoint.dart';
import '../../../../core/presentation/snack.dart';
import '../connection_notifier.dart';
import '../settings_providers.dart';
import 'connection_status_view.dart';
import 'endpoint_fields.dart';

class EndpointSection extends ConsumerStatefulWidget {
  const EndpointSection({super.key});

  @override
  ConsumerState<EndpointSection> createState() => _EndpointSectionState();
}

class _EndpointSectionState extends ConsumerState<EndpointSection> {
  late final _url = TextEditingController(
    text: ref.read(settingsProvider).baseUrl,
  );
  final _token = TextEditingController();

  /// The stored token is only replaced once the user edits the field, so a
  /// slow or failed read can never erase it.
  bool _tokenEdited = false;

  @override
  void initState() {
    super.initState();
    _loadToken();
  }

  Future<void> _loadToken() => runReporting(context, () async {
    final token = await ref.read(tokenRepositoryProvider).read();
    if (mounted && !_tokenEdited) _token.text = token ?? '';
  });

  @override
  void dispose() {
    _url.dispose();
    _token.dispose();
    super.dispose();
  }

  Future<bool> _save() => runReporting(context, () async {
    final url = _url.text.trim();
    if (url.isNotEmpty) Endpoint.parse(url);
    final tokens = ref.read(tokenRepositoryProvider);
    final notifier = ref.read(settingsProvider.notifier);
    if (_tokenEdited) await tokens.write(_token.text);
    // Read after the await so a concurrent change is not overwritten.
    await notifier.update(ref.read(settingsProvider).copyWith(baseUrl: url));
  });

  Future<void> _test() async {
    if (await _save() && mounted) {
      await ref.read(connectionProvider.notifier).test();
    }
  }

  Future<void> _saveAndConfirm() async {
    if (await _save() && mounted) showSnack(context, 'Endpoint saved');
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      EndpointFields(
        url: _url,
        token: _token,
        onUrlEdited: ref.read(connectionProvider.notifier).reset,
        onTokenEdited: () {
          _tokenEdited = true;
          ref.read(connectionProvider.notifier).reset();
        },
      ),
      const SizedBox(height: 12),
      Wrap(
        spacing: 8,
        children: [
          FilledButton(onPressed: _saveAndConfirm, child: const Text('Save')),
          OutlinedButton(
            onPressed: _test,
            child: const Text('Test connection'),
          ),
        ],
      ),
      const ConnectionStatusView(),
    ],
  );
}
