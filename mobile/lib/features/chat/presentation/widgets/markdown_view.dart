import 'package:material_ui/material_ui.dart';
import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';

import '../../../../core/theme/app_theme.dart';
import '../../../../core/theme/sdk_material_scope.dart';
import 'code_block_builder.dart';

class MarkdownView extends StatelessWidget {
  const MarkdownView(this.data, {super.key});

  final String data;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final body = theme.textTheme.bodyMedium;
    // Selection comes from `SelectionArea`. `MarkdownBody.selectable` would
    // need the localizations of the deprecated SDK Material library.
    return SelectionArea(
      child: SdkMaterialScope(
        child: MarkdownBody(
          data: data,
          builders: {'pre': CodeBlockBuilder()},
          // Never fetch images: a prompt-injected reply could put file
          // contents in an image URL and leak them to a remote host.
          imageBuilder: (uri, title, alt) => Text('[image: ${alt ?? uri}]'),
          styleSheet: MarkdownStyleSheet(
            p: body,
            listBullet: body,
            tableBody: body,
            code: body?.copyWith(
              fontFamily: monoFont,
              fontFamilyFallback: monoFallback,
              backgroundColor: theme.colorScheme.surfaceContainerHighest,
            ),
            codeblockDecoration: const BoxDecoration(),
            codeblockPadding: EdgeInsets.zero,
            // The package default is light blue, unreadable in dark mode.
            blockquoteDecoration: BoxDecoration(
              color: theme.colorScheme.surfaceContainerHighest,
              borderRadius: BorderRadius.circular(4),
            ),
            blockquotePadding: const EdgeInsets.all(8),
          ),
        ),
      ),
    );
  }
}
