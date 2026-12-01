import 'package:material_ui/material_ui.dart';

enum UnsavedChoice { save, discard }

/// Returns null when the user cancels.
Future<UnsavedChoice?> showUnsavedDialog(BuildContext context) =>
    showDialog<UnsavedChoice>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Unsaved changes'),
        content: const Text('Save your changes before leaving the editor?'),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: const Text('Cancel'),
          ),
          TextButton(
            onPressed: () => Navigator.pop(context, UnsavedChoice.discard),
            child: const Text('Discard'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, UnsavedChoice.save),
            child: const Text('Save'),
          ),
        ],
      ),
    );
