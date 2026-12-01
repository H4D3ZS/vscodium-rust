import 'dart:io';

import 'package:device_info_plus/device_info_plus.dart';

import '../domain/local_engine.dart';

class DeviceRamPlus implements DeviceRam {
  const DeviceRamPlus();

  @override
  Future<int?> totalBytes() async {
    try {
      final info = DeviceInfoPlugin();
      // Both fields are in megabytes.
      final mb = Platform.isAndroid
          ? (await info.androidInfo).physicalRamSize
          : (await info.iosInfo).physicalRamSize;
      return mb > 0 ? mb * 1024 * 1024 : null;
    } catch (_) {
      return null;
    }
  }
}
