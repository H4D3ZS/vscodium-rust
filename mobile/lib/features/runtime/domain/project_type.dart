enum ProjectType { python, node, web, dart, c, unknown }

/// Guesses the kind of project from its root-level files. [paths] are
/// project-relative and `/`-separated; only the root counts.
ProjectType detectProjectType(Iterable<String> paths) {
  final root = {
    for (final path in paths)
      if (!path.contains('/')) path,
  };
  bool has(String name) => root.contains(name);
  bool hasExt(String ext) => root.any((name) => name.endsWith(ext));
  if (has('pubspec.yaml')) return ProjectType.dart;
  if (has('package.json')) return ProjectType.node;
  if (has('requirements.txt') || has('pyproject.toml') || hasExt('.py')) {
    return ProjectType.python;
  }
  if (hasExt('.c')) return ProjectType.c;
  if (has('index.html')) return ProjectType.web;
  return ProjectType.unknown;
}
