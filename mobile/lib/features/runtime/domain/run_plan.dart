import 'dart:convert';

import 'project_type.dart';
import 'shell_quote.dart';

/// What the Run button does for a project.
class RunPlan {
  const RunPlan({
    this.packages = const [],
    this.command,
    this.previewPort,
    this.staticEntry,
    this.unsupportedReason,
  });

  /// Alpine packages installed on demand before [command] runs.
  final List<String> packages;

  /// A shell command, or null when there is nothing to execute.
  final String? command;

  /// A dev server's port; the app then offers a WebView preview.
  final int? previewPort;

  /// A project file that can be previewed without a runtime.
  final String? staticEntry;

  final String? unsupportedReason;

  /// [command] preceded by installing whichever [packages] are missing.
  String? get script {
    final run = command;
    if (run == null) return null;
    if (packages.isEmpty) return run;
    final list = packages.join(' ');
    return 'for p in $list; do apk info -e \$p >/dev/null || '
        'NEED="\$NEED \$p"; done; '
        '[ -z "\$NEED" ] || apk add --no-progress \$NEED || exit 1; $run';
  }
}

/// Builds the plan for [type] from the root files [paths]. [manifest] is the
/// text of `package.json` (node) or `requirements.txt` (python), if any.
RunPlan planRun(
  ProjectType type,
  Iterable<String> paths, {
  String manifest = '',
}) {
  final root = {
    for (final path in paths)
      if (!path.contains('/')) path,
  };
  switch (type) {
    case ProjectType.python:
      return _python(root, manifest.toLowerCase());
    case ProjectType.node:
      return _node(root, manifest);
    case ProjectType.web:
      return const RunPlan(
        packages: ['python3'],
        command: 'python3 -m http.server 8080',
        previewPort: 8080,
        staticEntry: 'index.html',
      );
    case ProjectType.c:
      final source = (root.toList()..sort()).firstWhere(
        (name) => name.endsWith('.c'),
      );
      return RunPlan(
        packages: const ['clang', 'musl-dev'],
        command: 'clang ${shellQuote(source)} -o /tmp/app && /tmp/app',
      );
    case ProjectType.dart:
      return const RunPlan(
        unsupportedReason:
            'Dart has no Alpine (musl) build, so Dart projects cannot run '
            'in this runtime yet.',
      );
    case ProjectType.unknown:
      return const RunPlan(
        unsupportedReason: 'Could not tell what kind of project this is.',
      );
  }
}

RunPlan _python(Set<String> root, String requirements) {
  final scripts = root.where((n) => n.endsWith('.py')).toList()..sort();
  final entry =
      [
        'main.py',
        'app.py',
      ].where(root.contains).followedBy(scripts).firstOrNull ??
      'main.py';
  final install = root.contains('requirements.txt')
      ? 'pip install -r requirements.txt && '
      : '';
  return RunPlan(
    packages: const ['python3', 'py3-pip'],
    command: '${install}python3 ${shellQuote(entry)}',
    previewPort: requirements.contains('flask') ? 5000 : null,
  );
}

RunPlan _node(Set<String> root, String packageJson) {
  Map<String, dynamic> json;
  try {
    json = jsonDecode(packageJson) as Map<String, dynamic>;
  } catch (_) {
    json = const {};
  }
  final scripts = json['scripts'] is Map ? json['scripts'] as Map : const {};
  final deps = {
    ...?(json['dependencies'] as Map?)?.keys,
    ...?(json['devDependencies'] as Map?)?.keys,
  };
  final script = scripts.containsKey('dev')
      ? 'dev'
      : scripts.containsKey('start')
      ? 'start'
      : null;
  final port = deps.contains('vite') ? 5173 : 3000;
  const servers = {
    'vite',
    'express',
    'next',
    'fastify',
    'koa',
    'react-scripts',
  };
  final serves = deps.any(servers.contains);
  final main = json['main'] is String ? json['main'] as String : 'index.js';
  return RunPlan(
    packages: const ['nodejs', 'npm'],
    command: script == null
        ? 'node ${shellQuote(main)}'
        : 'npm install && npm run $script${deps.contains('vite') ? ' -- --host 0.0.0.0' : ''}',
    previewPort: serves ? port : null,
  );
}
