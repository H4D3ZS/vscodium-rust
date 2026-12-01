import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:re_editor/re_editor.dart';

import 'fakes/pumping.dart';
import 'fakes/test_app.dart';

Future<void> openFile(WidgetTester tester) async {
  await tap(tester, find.text('Workspace'));
  await tap(tester, find.text('demo'));
  await tap(tester, find.text('main.rs'));
}

void main() {
  for (final dark in [true, false]) {
    testWidgets('editor opens and asks AI (dark: $dark)', (tester) async {
      final app = TestApp();
      await app.pump(tester, theme: dark ? .dark : .light);
      await openFile(tester);
      expect(find.byType(CodeEditor), findsOneWidget);
      expect(find.byType(DefaultCodeLineNumber), findsOneWidget);
      await tap(tester, find.byTooltip('Ask AI about this file or selection'));
      expect(find.byType(CodeEditor), findsNothing);
      expect(find.widgetWithText(InputChip, 'main.rs'), findsOneWidget);
      await tap(tester, find.byTooltip('Send'));
      final sent = app.backend.requests.single.messages.single.promptText;
      expect(sent, contains('run();'));
      await tap(tester, find.byTooltip('Stop'));
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('unsaved edits are guarded, then saved', (tester) async {
    final app = TestApp();
    await app.pump(tester);
    await openFile(tester);
    final editor = tester.widget<CodeEditor>(find.byType(CodeEditor));
    editor.controller!.text = 'changed';
    await advance(tester);
    await tap(tester, find.byType(BackButton));
    expect(find.text('Unsaved changes'), findsOneWidget);
    await tap(tester, find.text('Cancel'));
    expect(find.byType(CodeEditor), findsOneWidget);
    await tap(tester, find.byType(BackButton));
    await tap(tester, find.widgetWithText(FilledButton, 'Save'));
    expect(app.workspace.files['main.rs'], 'changed');
    expect(find.byType(CodeEditor), findsNothing);
  });

  testWidgets('renames a file from the tree', (tester) async {
    final app = TestApp();
    await app.pump(tester);
    await tap(tester, find.text('Workspace'));
    await tap(tester, find.text('demo'));
    await tap(tester, find.byIcon(Icons.more_vert));
    await tap(tester, find.text('Rename'));
    await tester.enterText(find.byType(TextField).last, 'lib.rs');
    await tap(tester, find.widgetWithText(FilledButton, 'Rename'));
    expect(app.workspace.files.keys, ['lib.rs']);
    expect(find.text('lib.rs'), findsOneWidget);
  });

  testWidgets('system back closes a project only on its tab', (tester) async {
    final app = TestApp();
    await app.pump(tester);
    await tap(tester, find.text('Workspace'));
    await tap(tester, find.text('demo'));
    await tap(tester, find.text('Chat').last);
    await tester.binding.handlePopRoute();
    await tap(tester, find.text('Workspace'));
    expect(find.text('main.rs'), findsOneWidget);
    await tester.binding.handlePopRoute();
    await advance(tester);
    expect(find.text('Projects'), findsOneWidget);
  });
}
