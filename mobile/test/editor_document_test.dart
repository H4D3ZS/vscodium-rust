import 'package:flutter_test/flutter_test.dart';
import 'package:vscodium_mobile/features/editor/domain/code_language.dart';
import 'package:vscodium_mobile/features/editor/presentation/editor_document.dart';

void main() {
  test('line endings and trailing newlines survive a round trip', () {
    for (final text in ['a\r\nb\r\n', 'a\nb\n', 'a\n\tb', '']) {
      final document = EditorDocument(text);
      expect(document.controller.text, text);
      expect(document.isDirty.value, isFalse);
      document.dispose();
    }
  });

  test('tracks unsaved changes', () {
    final document = EditorDocument('a');
    document.controller.text = 'b';
    expect(document.isDirty.value, isTrue);
    document.markSaved(document.controller.codeLines);
    expect(document.isDirty.value, isFalse);
    document.dispose();
  });

  test('maps file names to highlighting languages', () {
    expect(languageForFile('src/main.RS'), 'rust');
    expect(languageForFile('Makefile'), isNull);
  });
}
