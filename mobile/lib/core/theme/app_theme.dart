import 'package:material_ui/material_ui.dart';

const _seed = Color(0xFF3B6EA8);

ThemeData appTheme(Brightness brightness) => ThemeData(
  colorScheme: ColorScheme.fromSeed(seedColor: _seed, brightness: brightness),
  inputDecorationTheme: const InputDecorationTheme(
    border: OutlineInputBorder(),
  ),
);

/// Monospace families that exist on iOS and Android respectively.
const monoFont = 'Menlo';
const monoFallback = ['monospace', 'Courier'];
