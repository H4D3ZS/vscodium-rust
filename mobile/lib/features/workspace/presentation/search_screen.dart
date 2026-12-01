import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/domain/app_failure.dart';
import '../../editor/presentation/editor_screen.dart';
import '../domain/project_search.dart';
import 'workspace_providers.dart';

class SearchScreen extends ConsumerStatefulWidget {
  const SearchScreen({required this.project, super.key});

  final String project;

  @override
  ConsumerState<SearchScreen> createState() => _SearchScreenState();
}

class _SearchScreenState extends ConsumerState<SearchScreen> {
  List<SearchHit>? _hits;
  String? _error;
  bool _busy = false;

  Future<void> _search(String query) async {
    setState(() => _busy = true);
    try {
      final hits = await searchProject(
        ref.read(workspaceRepositoryProvider),
        widget.project,
        query.trim(),
      );
      if (mounted) {
        setState(() {
          _hits = hits;
          _error = null;
        });
      }
    } catch (error) {
      if (mounted) setState(() => _error = describeError(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final hits = _hits;
    return Scaffold(
      appBar: AppBar(
        title: TextField(
          autofocus: true,
          textInputAction: TextInputAction.search,
          decoration: const InputDecoration(
            hintText: 'Search in files',
            border: InputBorder.none,
          ),
          onSubmitted: _search,
        ),
      ),
      body: Column(
        children: [
          if (_busy) const LinearProgressIndicator(),
          if (_error != null) ListTile(title: Text(_error!)),
          if (hits != null && hits.isEmpty)
            const ListTile(title: Text('No matches.')),
          Expanded(
            child: ListView(
              children: [
                for (final hit in hits ?? const <SearchHit>[])
                  ListTile(
                    dense: true,
                    title: Text(hit.text, maxLines: 1),
                    subtitle: Text('${hit.path}:${hit.line}'),
                    onTap: () => openEditor(context, (
                      project: widget.project,
                      path: hit.path,
                    )),
                  ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
