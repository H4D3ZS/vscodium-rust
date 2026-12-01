import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../workspace/domain/workspace_entry.dart';

class EditorTabs {
  const EditorTabs({
    this.files = const [],
    this.active = 0,
    this.dirty = const {},
    this.shown = false,
  });

  final List<FileRef> files;
  final int active;

  /// Tabs with unsaved changes.
  final Set<FileRef> dirty;

  /// Whether the editor screen is on the navigation stack.
  final bool shown;

  EditorTabs copyWith({
    List<FileRef>? files,
    int? active,
    Set<FileRef>? dirty,
    bool? shown,
  }) => EditorTabs(
    files: files ?? this.files,
    active: active ?? this.active,
    dirty: dirty ?? this.dirty,
    shown: shown ?? this.shown,
  );
}

class OpenTabsNotifier extends Notifier<EditorTabs> {
  @override
  EditorTabs build() => const EditorTabs();

  /// Opens [file] in a tab, or switches to it if it is already open.
  void open(FileRef file) {
    final index = state.files.indexOf(file);
    state = index >= 0
        ? state.copyWith(active: index)
        : state.copyWith(
            files: [...state.files, file],
            active: state.files.length,
          );
  }

  void select(int index) => state = state.copyWith(active: index);

  void close(FileRef file) {
    final files = [...state.files]..remove(file);
    state = state.copyWith(
      files: files,
      active: state.active.clamp(0, files.isEmpty ? 0 : files.length - 1),
      dirty: {...state.dirty}..remove(file),
    );
  }

  void setDirty(FileRef file, bool value) {
    if (state.dirty.contains(file) == value) return;
    state = state.copyWith(
      dirty: value ? {...state.dirty, file} : ({...state.dirty}..remove(file)),
    );
  }

  void setShown(bool shown) {
    state = shown ? state.copyWith(shown: true) : const EditorTabs();
  }
}

final openTabsProvider = NotifierProvider<OpenTabsNotifier, EditorTabs>(
  OpenTabsNotifier.new,
);
