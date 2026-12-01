import 'package:path/path.dart' as p;

/// Where everything the Android runtime needs lives on disk.
class AndroidLayout {
  const AndroidLayout({
    required this.nativeLibDir,
    required this.filesDir,
    required this.projectsDir,
  });

  /// The APK's native-library directory: the only place an app targeting
  /// API 29+ may execute files from. `proot` ships there as `libproot.so`.
  final String nativeLibDir;
  final String filesDir;
  final String projectsDir;

  String get rootfs => p.join(filesDir, 'rootfs');

  /// proot's own libraries, symlinked under their real sonames.
  String get libs => p.join(filesDir, 'proot-libs');

  String get tmp => p.join(filesDir, 'proot-tmp');

  String get proot => p.join(nativeLibDir, 'libproot.so');

  String get marker => p.join(rootfs, '.vscodium-ready');
}

/// The host-side environment proot needs to start and find its loader.
Map<String, String> prootEnvironment(AndroidLayout layout) => {
  'PROOT_LOADER': p.join(layout.nativeLibDir, 'libproot-loader.so'),
  'PROOT_TMP_DIR': layout.tmp,
  'LD_LIBRARY_PATH': layout.libs,
};

/// proot arguments that run [command] (or a login shell) in the rootfs as a
/// fake root user, with the projects folder mounted at `/projects`.
List<String> prootArguments(
  AndroidLayout layout, {
  required String project,
  String? command,
}) => [
  '--kill-on-exit',
  '--link2symlink',
  '-0',
  '-r',
  layout.rootfs,
  '-b',
  '/dev',
  '-b',
  '/proc',
  '-b',
  '/sys',
  '-b',
  '${layout.projectsDir}:/projects',
  '-w',
  project.isEmpty ? '/projects' : '/projects/$project',
  // Starts from an empty environment so nothing of the host leaks in.
  '/usr/bin/env',
  '-i',
  'HOME=/root',
  'TERM=xterm-256color',
  'LANG=C.UTF-8',
  'PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin',
  '/bin/sh',
  if (command == null) '-l' else ...['-c', command],
];
