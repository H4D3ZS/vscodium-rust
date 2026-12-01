import '../../../core/domain/app_failure.dart';

/// Returns the trimmed [input] if it is safe as a single path segment.
String validateEntryName(String input) {
  final name = input.trim();
  if (name.isEmpty) throw const AppFailure('The name cannot be empty.');
  if (name == '.' || name == '..') {
    throw AppFailure('"$name" is a reserved name.');
  }
  if (name.contains(RegExp(r'[/\\\x00-\x1f]'))) {
    throw const AppFailure(
      'Names cannot contain slashes or control characters.',
    );
  }
  if (name.length > 200) throw const AppFailure('That name is too long.');
  return name;
}
