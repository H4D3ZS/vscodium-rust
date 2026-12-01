import 'package:material_ui/material_ui.dart';

class ErrorBanner extends StatelessWidget {
  const ErrorBanner(this.message, {super.key});

  final String message;

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return Container(
      width: double.infinity,
      constraints: const BoxConstraints(maxHeight: 120),
      color: colors.errorContainer,
      padding: const EdgeInsets.all(12),
      child: SingleChildScrollView(
        child: Text(message, style: TextStyle(color: colors.onErrorContainer)),
      ),
    );
  }
}
