/// A file, or part of one, that travels with a chat message.
class ContextAttachment {
  const ContextAttachment._(
    this.name,
    this.content, {
    required this.isSelection,
    required this.isTruncated,
  });

  /// Cuts [content] at [maxChars] so one file cannot exhaust memory or a
  /// local model's context window.
  factory ContextAttachment.capped({
    required String name,
    required String content,
    bool isSelection = false,
    int maxChars = defaultMaxChars,
  }) {
    final truncated = content.length > maxChars;
    return ContextAttachment._(
      name,
      truncated ? content.substring(0, maxChars) : content,
      isSelection: isSelection,
      isTruncated: truncated,
    );
  }

  static const defaultMaxChars = 48000;

  final String name;
  final String content;
  final bool isSelection;
  final bool isTruncated;

  String get label =>
      '${isSelection ? 'Selection from ' : ''}$name'
      '${isTruncated ? ' (truncated)' : ''}';

  /// Markdown block sent to the model. The fence is longer than any backtick
  /// run in the content, so the file cannot close it early.
  String toPromptBlock() {
    var longest = 2;
    for (final match in RegExp(r'`+').allMatches(content)) {
      final length = match.end - match.start;
      if (length > longest) longest = length;
    }
    final fence = '`' * (longest + 1);
    return '$label:\n$fence\n$content\n$fence';
  }
}
