import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'core/navigation/home_tab.dart';
import 'features/chat/presentation/chat_screen.dart';
import 'features/runtime/presentation/terminal_screen.dart';
import 'features/settings/presentation/settings_screen.dart';
import 'features/workspace/presentation/workspace_screen.dart';

class HomeShell extends ConsumerWidget {
  const HomeShell({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final tab = ref.watch(homeTabProvider);
    return Scaffold(
      // Keeps every tab alive, so a reply keeps streaming across tabs.
      body: IndexedStack(
        index: tab.index,
        children: const [
          ChatScreen(),
          WorkspaceScreen(),
          TerminalScreen(),
          SettingsScreen(),
        ],
      ),
      bottomNavigationBar: NavigationBar(
        selectedIndex: tab.index,
        onDestinationSelected: (index) =>
            ref.read(homeTabProvider.notifier).select(HomeTab.values[index]),
        destinations: const [
          NavigationDestination(icon: Icon(Icons.chat_outlined), label: 'Chat'),
          NavigationDestination(
            icon: Icon(Icons.folder_outlined),
            label: 'Workspace',
          ),
          NavigationDestination(icon: Icon(Icons.terminal), label: 'Terminal'),
          NavigationDestination(
            icon: Icon(Icons.settings_outlined),
            label: 'Settings',
          ),
        ],
      ),
    );
  }
}
