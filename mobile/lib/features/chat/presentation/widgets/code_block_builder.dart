import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';
import 'package:markdown/markdown.dart' as md;

import '../../../../core/presentation/snack.dart';
import '../../../../core/theme/app_theme.dart';

/// Renders fenced code with horizontal scrolling and a copy button.
class CodeBlockBuilder extends MarkdownElementBuilder {
  @override
  bool isBlockElement() => true;

  /// The text is drawn by [visitElementAfterWithContext] instead.
  @override
  Widget? visitText(md.Text text, TextStyle? preferredStyle) =>
      const SizedBox.shrink();

  @override
  Widget visitElementAfterWithContext(
    BuildContext context,
    md.Element element,
    TextStyle? preferredStyle,
    TextStyle? parentStyle,
  ) => _CodeBlock(element.textContent.replaceFirst(RegExp(r'\n$'), ''));
}

class _CodeBlock extends StatelessWidget {
  const _CodeBlock(this.code);

  final String code;

  Future<void> _copy(BuildContext context) async {
    await Clipboard.setData(ClipboardData(text: code));
    if (context.mounted) showSnack(context, 'Code copied');
  }

  @override
  Widget build(BuildContext context) => Container(
    width: double.infinity,
    decoration: BoxDecoration(
      color: Theme.of(context).colorScheme.surfaceContainerLowest,
      borderRadius: BorderRadius.circular(8),
    ),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.end,
      children: [
        IconButton(
          tooltip: 'Copy code',
          iconSize: 18,
          visualDensity: VisualDensity.compact,
          onPressed: () => _copy(context),
          icon: const Icon(Icons.copy),
        ),
        Align(
          alignment: Alignment.centerLeft,
          child: SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            padding: const EdgeInsets.fromLTRB(12, 0, 12, 12),
            child: Text(
              code,
              style: const TextStyle(
                fontFamily: monoFont,
                fontFamilyFallback: monoFallback,
                fontSize: 13,
              ),
            ),
          ),
        ),
      ],
    ),
  );
}
