import '../domain/runtime.dart';

/// iOS cannot yet run code. Only a project's static `index.html` can be
/// previewed (in a WebView, with no runtime at all). See the README for the
/// iSH-based plan.
class IosRuntime extends Runtime {
  const IosRuntime();

  static const message = 'Running code is not supported on iOS yet.';

  @override
  String get name => 'iOS (preview only)';

  @override
  RuntimeCapabilities get capabilities =>
      const RuntimeCapabilities(staticPreview: true);

  @override
  Future<bool> isReady() async => false;

  @override
  Stream<BootstrapEvent> bootstrap() =>
      Stream.error(const RuntimeUnsupported(message));

  @override
  Future<RuntimeProcess> start({
    required String project,
    String? command,
    int rows = 24,
    int columns = 80,
  }) => Future.error(const RuntimeUnsupported(message));
}
