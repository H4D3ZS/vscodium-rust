/// An error whose [message] is safe and useful to show to the user.
class AppFailure implements Exception {
  const AppFailure(this.message);

  final String message;

  @override
  String toString() => message;
}

String describeError(Object error) =>
    error is AppFailure ? error.message : 'Unexpected error: $error';
