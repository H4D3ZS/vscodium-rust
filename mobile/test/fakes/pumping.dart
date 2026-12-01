import 'package:flutter_test/flutter_test.dart';

/// `pumpAndSettle` never returns while a spinner or cursor is animating.
Future<void> advance(WidgetTester tester) async {
  for (var frame = 0; frame < 8; frame++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

Future<void> tap(WidgetTester tester, Finder finder) async {
  await tester.tap(finder);
  await advance(tester);
}
