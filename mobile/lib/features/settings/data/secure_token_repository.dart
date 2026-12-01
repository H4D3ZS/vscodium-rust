import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import '../domain/settings_repository.dart';

/// Keeps the bearer token in the iOS Keychain / Android Keystore.
class SecureTokenRepository implements TokenRepository {
  const SecureTokenRepository([
    this._storage = const FlutterSecureStorage(
      iOptions: IOSOptions(
        accessibility: KeychainAccessibility.first_unlock_this_device,
      ),
    ),
  ]);

  static const _key = 'bearer_token';

  final FlutterSecureStorage _storage;

  @override
  Future<String?> read() => _storage.read(key: _key);

  @override
  Future<void> write(String? token) {
    final value = token?.trim() ?? '';
    return value.isEmpty
        ? _storage.delete(key: _key)
        : _storage.write(key: _key, value: value);
  }
}
