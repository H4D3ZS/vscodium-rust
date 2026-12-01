import '../../chat/domain/chat_message.dart';

/// The inference engine behind on-device chat. The real one wraps llama.cpp;
/// tests use a fake.
abstract interface class LocalEngine {
  /// The path of the loaded model, or null when nothing is loaded.
  String? get loadedPath;

  /// The vision projector loaded with the model, or null.
  String? get loadedProjector;

  /// Replaces any loaded model. Throws `AppFailure` if it cannot be loaded.
  Future<void> load(
    String modelPath, {
    String? projectorPath,
    int contextSize = 4096,
  });

  /// Streams reply fragments. Cancelling the subscription stops generation.
  /// The model's own chat template is applied; [thinking] sets its
  /// `enable_thinking` option.
  Stream<String> generate(
    List<ChatMessage> messages,
    double temperature, {
    bool thinking = false,
  });

  Future<void> unload();
}

/// Reads the device's total memory, or null if it cannot be determined.
abstract interface class DeviceRam {
  Future<int?> totalBytes();
}
