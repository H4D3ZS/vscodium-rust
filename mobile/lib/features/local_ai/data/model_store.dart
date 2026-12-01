import 'dart:io';

import 'package:path/path.dart' as p;

import '../../../core/domain/app_failure.dart';

typedef InstalledModel = ({String file, int bytes});

/// The folder holding downloaded `.gguf` files. Partial downloads
/// (`*.part`) count toward storage use but are not listed as installed.
/// Vision projector files (`mmproj`) are stored here but never listed as models.
class ModelStore {
  ModelStore(this._root);

  final Future<Directory> Function() _root;

  Future<File> fileFor(String name) async {
    final safe = p.basename(name);
    if (safe != name || safe.isEmpty || safe.startsWith('.')) {
      throw AppFailure('Invalid model file name: "$name".');
    }
    final dir = await _root();
    await dir.create(recursive: true);
    return File(p.join(dir.path, safe));
  }

  /// The path of an installed model, or null.
  Future<String?> pathOf(String name) async {
    final file = await fileFor(name);
    return await file.exists() ? file.path : null;
  }

  Future<List<InstalledModel>> installed() async {
    final dir = await _root();
    if (!await dir.exists()) return const [];
    return [
      await for (final item in dir.list(followLinks: false))
        if (item is File &&
            item.path.endsWith('.gguf') &&
            !p.basename(item.path).contains('mmproj'))
          (file: p.basename(item.path), bytes: await item.length()),
    ]..sort((a, b) => a.file.compareTo(b.file));
  }

  /// Bytes used by every file in the folder, partial downloads included.
  Future<int> usedBytes() async {
    final dir = await _root();
    if (!await dir.exists()) return 0;
    var total = 0;
    await for (final item in dir.list(followLinks: false)) {
      if (item is File) total += await item.length();
    }
    return total;
  }

  Future<void> delete(String name) async {
    final file = await fileFor(name);
    for (final target in [file, File('${file.path}.part')]) {
      if (await target.exists()) await target.delete();
    }
  }
}
