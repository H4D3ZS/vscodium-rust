import '../../chat/domain/chat_message.dart';

/// The inference engine behind on-device chat. The real one wraps llama.cpp;
/// tests use a fake.
abstract interface class LocalEngine {
  /// The path of the loaded model, or null when nothing is loaded.
  String? get loadedPath;

  /// Replaces any loaded model. Throws `AppFailure` if it cannot be loaded.
  Future<void> load(String modelPath);

  /// Streams reply fragments. Cancelling the subscription stops generation.
  Stream<String> generate(List<ChatMessage> messages, double temperature);

  Future<void> unload();
}

/// Reads the device's total memory, or null if it cannot be determined.
abstract interface class DeviceRam {
  Future<int?> totalBytes();
}
