// `flutter_markdown_plus` and `re_editor` still read the theme of the
// deprecated in-SDK Material library, which `material_ui` does not provide.
// Delete this file once both packages move to `material_ui`.
// ignore: deprecated_member_use
import 'package:flutter/material.dart' as sdk;
import 'package:material_ui/material_ui.dart';

/// Gives those packages a theme matching the app's colours and brightness.
class SdkMaterialScope extends StatelessWidget {
  const SdkMaterialScope({required this.child, super.key});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return sdk.Theme(
      data: sdk.ThemeData(
        colorScheme: sdk.ColorScheme.fromSeed(
          seedColor: colors.primary,
          brightness: colors.brightness,
        ).copyWith(primary: colors.primary, onSurface: colors.onSurface),
      ),
      child: child,
    );
  }
}
