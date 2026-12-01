import 'context_attachment.dart';

enum ChatRole { user, assistant }

class ChatMessage {
  const ChatMessage({
    required this.id,
    required this.role,
    required this.text,
    this.attachment,
    this.imagePath,
  });

  final int id;
  final ChatRole role;
  final String text;
  final ContextAttachment? attachment;

  /// A screenshot sent with this message to a vision-capable local model.
  /// Not kept in saved history.
  final String? imagePath;

  /// What the model receives: the attached file followed by the typed text.
  String get promptText {
    final file = attachment;
    if (file == null) return text;
    if (text.isEmpty) return file.toPromptBlock();
    return '${file.toPromptBlock()}\n\n$text';
  }

  int get sizeInChars => text.length + (attachment?.content.length ?? 0);

  ChatMessage withText(String value) => ChatMessage(
    id: id,
    role: role,
    text: value,
    attachment: attachment,
    imagePath: imagePath,
  );
}
