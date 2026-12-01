import 'package:re_editor/re_editor.dart';
import 'package:re_highlight/languages/bash.dart';
import 'package:re_highlight/languages/c.dart';
import 'package:re_highlight/languages/cpp.dart';
import 'package:re_highlight/languages/css.dart';
import 'package:re_highlight/languages/dart.dart';
import 'package:re_highlight/languages/go.dart';
import 'package:re_highlight/languages/ini.dart';
import 'package:re_highlight/languages/java.dart';
import 'package:re_highlight/languages/javascript.dart';
import 'package:re_highlight/languages/json.dart';
import 'package:re_highlight/languages/kotlin.dart';
import 'package:re_highlight/languages/markdown.dart';
import 'package:re_highlight/languages/python.dart';
import 'package:re_highlight/languages/rust.dart';
import 'package:re_highlight/languages/swift.dart';
import 'package:re_highlight/languages/typescript.dart';
import 'package:re_highlight/languages/xml.dart';
import 'package:re_highlight/languages/yaml.dart';
import 'package:re_highlight/re_highlight.dart';
import 'package:re_highlight/styles/atom-one-dark.dart';
import 'package:re_highlight/styles/atom-one-light.dart';

final _modes = <String, Mode>{
  'bash': langBash,
  'c': langC,
  'cpp': langCpp,
  'css': langCss,
  'dart': langDart,
  'go': langGo,
  'ini': langIni,
  'java': langJava,
  'javascript': langJavascript,
  'json': langJson,
  'kotlin': langKotlin,
  'markdown': langMarkdown,
  'python': langPython,
  'rust': langRust,
  'swift': langSwift,
  'typescript': langTypescript,
  'xml': langXml,
  'yaml': langYaml,
};

/// Highlighting for [languageId], or null to render plain text.
CodeHighlightTheme? highlightThemeFor(
  String? languageId, {
  required bool dark,
}) {
  final mode = _modes[languageId];
  if (languageId == null || mode == null) return null;
  return CodeHighlightTheme(
    languages: {languageId: CodeHighlightThemeMode(mode: mode)},
    theme: dark ? atomOneDarkTheme : atomOneLightTheme,
  );
}
