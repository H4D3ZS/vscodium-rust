import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:http/http.dart' as http;
import 'package:path/path.dart' as p;

import '../../../core/domain/app_failure.dart';
import '../domain/runtime.dart';
import 'proot_command.dart';

/// Unpacks a `.tar.gz` into a directory. The default shells out to the
/// system `tar` (toybox on Android), which keeps symlinks and modes.
typedef Extractor = Future<void> Function(File archive, Directory into);

Future<void> systemTar(File archive, Directory into) async {
  final result = await Process.run('tar', [
    '-xzf',
    archive.path,
    '-C',
    into.path,
  ]);
  if (result.exitCode != 0) {
    throw AppFailure('Could not unpack the root filesystem: ${result.stderr}');
  }
}

/// Downloads the newest Alpine minirootfs for aarch64, checks its sha256
/// against Alpine's own release index, and unpacks it.
class AndroidBootstrap {
  AndroidBootstrap(
    this._client, {
    this.extract = systemTar,
    this.mirror =
        'https://dl-cdn.alpinelinux.org/alpine/latest-stable/releases/aarch64',
  });

  final http.Client _client;
  final Extractor extract;
  final String mirror;

  Stream<BootstrapEvent> run(AndroidLayout layout) async* {
    yield (message: 'Looking up the latest Alpine release', fraction: null);
    final index = await _text('$mirror/latest-releases.yaml');
    final release = parseMinirootfs(index);
    final root = Directory(layout.rootfs);
    final archive = File(p.join(layout.filesDir, release.file));
    await archive.parent.create(recursive: true);
    yield (message: 'Downloading ${release.file}', fraction: 0.1);
    final response = await _client.get(Uri.parse('$mirror/${release.file}'));
    if (response.statusCode != 200) {
      throw AppFailure('Download failed: HTTP ${response.statusCode}.');
    }
    if (sha256.convert(response.bodyBytes).toString() != release.sha256) {
      throw const AppFailure('Checksum mismatch; nothing was installed.');
    }
    await archive.writeAsBytes(response.bodyBytes);
    yield (message: 'Unpacking', fraction: 0.6);
    if (await root.exists()) await root.delete(recursive: true);
    await root.create(recursive: true);
    await extract(archive, root);
    await archive.delete();
    await _configure(layout);
    yield (message: 'Ready', fraction: 1.0);
  }

  Future<void> _configure(AndroidLayout layout) async {
    await File(p.join(layout.rootfs, 'etc', 'resolv.conf'))
        .writeAsString('nameserver 1.1.1.1\nnameserver 8.8.8.8\n');
    // proot's libraries need their sonames; the APK can only hold lib*.so.
    final libs = Directory(layout.libs);
    if (await libs.exists()) await libs.delete(recursive: true);
    await libs.create(recursive: true);
    for (final (soname, shipped) in const [
      ('libtalloc.so.2', 'libtalloc.so'),
      ('libandroid-shmem.so', 'libandroid-shmem.so'),
    ]) {
      await Link(p.join(layout.libs, soname))
          .create(p.join(layout.nativeLibDir, shipped));
    }
    await File(layout.marker).writeAsString('ok');
  }

  Future<String> _text(String url) async {
    final response = await _client.get(Uri.parse(url));
    if (response.statusCode != 200) {
      throw AppFailure('Could not reach Alpine: HTTP ${response.statusCode}.');
    }
    return response.body;
  }
}

typedef MinirootfsRelease = ({String file, String sha256});

/// Reads the `alpine-minirootfs` entry from Alpine's `latest-releases.yaml`.
MinirootfsRelease parseMinirootfs(String yaml) {
  final entry = RegExp(
    r'flavor: alpine-minirootfs\s+file: (\S+)[\s\S]*?sha256: ([0-9a-f]{64})',
  ).firstMatch(yaml);
  if (entry == null) {
    throw const AppFailure('Alpine published no minirootfs for this device.');
  }
  return (file: entry.group(1)!, sha256: entry.group(2)!);
}
