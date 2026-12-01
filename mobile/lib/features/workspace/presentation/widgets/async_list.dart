import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../../core/domain/app_failure.dart';

/// A list that also covers the loading, error and empty cases.
class AsyncList<T> extends StatelessWidget {
  const AsyncList({
    required this.value,
    required this.emptyMessage,
    required this.itemBuilder,
    super.key,
  });

  final AsyncValue<List<T>> value;
  final String emptyMessage;
  final Widget Function(BuildContext context, T item) itemBuilder;

  @override
  Widget build(BuildContext context) => value.when(
    loading: () => const Center(child: CircularProgressIndicator()),
    error: (error, _) => Center(
      child: Padding(
        padding: const EdgeInsets.all(24),
        child: Text(describeError(error), textAlign: TextAlign.center),
      ),
    ),
    data: (items) => items.isEmpty
        ? Center(child: Text(emptyMessage, textAlign: TextAlign.center))
        : ListView.builder(
            padding: const EdgeInsets.only(bottom: 88),
            itemCount: items.length,
            itemBuilder: (context, index) => itemBuilder(context, items[index]),
          ),
  );
}
