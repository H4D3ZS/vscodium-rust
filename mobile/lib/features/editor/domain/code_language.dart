const _languageByExtension = <String, String>{
  'bash': 'bash',
  'sh': 'bash',
  'zsh': 'bash',
  'c': 'c',
  'h': 'c',
  'cc': 'cpp',
  'cpp': 'cpp',
  'hpp': 'cpp',
  'css': 'css',
  'dart': 'dart',
  'go': 'go',
  'ini': 'ini',
  'toml': 'ini',
  'java': 'java',
  'js': 'javascript',
  'jsx': 'javascript',
  'mjs': 'javascript',
  'json': 'json',
  'kt': 'kotlin',
  'kts': 'kotlin',
  'md': 'markdown',
  'py': 'python',
  'rs': 'rust',
  'swift': 'swift',
  'ts': 'typescript',
  'tsx': 'typescript',
  'html': 'xml',
  'xml': 'xml',
  'svg': 'xml',
  'plist': 'xml',
  'yaml': 'yaml',
  'yml': 'yaml',
};

/// The highlighting language id for [fileName], or null for plain text.
String? languageForFile(String fileName) {
  final dot = fileName.lastIndexOf('.');
  if (dot < 0) return null;
  return _languageByExtension[fileName.substring(dot + 1).toLowerCase()];
}
