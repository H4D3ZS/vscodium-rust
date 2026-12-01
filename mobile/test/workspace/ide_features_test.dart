import 'dart:io';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences_platform_interface/in_memory_shared_preferences_async.dart';
import 'package:shared_preferences_platform_interface/shared_preferences_async_platform_interface.dart';
import 'package:vscodium_mobile/core/domain/app_failure.dart';
import 'package:vscodium_mobile/features/chat/data/prefs_chat_history_store.dart';
import 'package:vscodium_mobile/features/chat/domain/chat_message.dart';
import 'package:vscodium_mobile/features/editor/presentation/editor_tabs.dart';
import 'package:vscodium_mobile/features/git/domain/git_service.dart';
import 'package:vscodium_mobile/features/local_ai/data/model_store.dart';
import 'package:vscodium_mobile/features/runtime/data/ios_runtime.dart';
import 'package:vscodium_mobile/features/workspace/data/local_workspace_repository.dart';
import 'package:vscodium_mobile/features/workspace/domain/palette.dart';
import 'package:vscodium_mobile/features/workspace/domain/project_search.dart';

import '../fakes/fake_runtime.dart';
import '../fakes/fake_workspace_repository.dart';

void main() {
  group('search', () {
    test('finds matches case-insensitively with line numbers', () async {
      final repo = FakeWorkspaceRepository()
        ..files['a.txt'] = 'one\nTwo needle\nthree'
        ..files['b.txt'] = 'NEEDLE here';
      final hits = await searchProject(repo, 'demo', 'needle');
      expect(hits.map((h) => (h.path, h.line)), [('a.txt', 2), ('b.txt', 1)]);
      expect(await searchProject(repo, 'demo', ''), isEmpty);
    });

    test('stops at the hit limit', () async {
      final repo = FakeWorkspaceRepository()..files['a.txt'] = 'x\n' * 10;
      expect(await searchProject(repo, 'demo', 'x', maxHits: 3), hasLength(3));
    });
  });

  group('palette', () {
    final items = [
      for (final title in ['Run project', 'Search in files', 'main.dart'])
        PaletteItem(title: title, run: () {}),
    ];

    test('ranks contiguous matches before scattered ones', () {
      expect(filterPalette(items, 'ar').map((i) => i.title), [
        'Search in files',
        'main.dart',
      ]);
      expect(filterPalette(items, 'rp').map((i) => i.title), ['Run project']);
    });

    test('an empty query keeps everything, a miss keeps nothing', () {
      expect(filterPalette(items, ' '), items);
      expect(filterPalette(items, 'zzz'), isEmpty);
    });
  });

  group('git', () {
    test('commit quotes the message and installs git first', () async {
      final runtime = FakeRuntime();
      await GitService(runtime).commit('demo', "it's done");
      final call = runtime.commands.single;
      expect(call.project, 'demo');
      expect(call.command, contains("commit -m 'it'\\''s done'"));
      expect(call.command, contains('apk add --no-progress git'));
      expect(call.command, contains('GIT_TERMINAL_PROMPT=0'));
    });

    test('a failing git surfaces its output', () async {
      final runtime = FakeRuntime(
        respond: (_) => (exitCode: 1, output: 'fatal: not a git repository\n'),
      );
      expect(
        GitService(runtime).status('demo'),
        throwsA(
          isA<AppFailure>().having(
            (e) => e.message,
            'message',
            'fatal: not a git repository',
          ),
        ),
      );
    });

    test('clone runs from the projects root', () async {
      final runtime = FakeRuntime();
      await GitService(runtime).clone('https://example.com/a.git', 'a');
      expect(runtime.commands.single.project, '');
      expect(
        runtime.commands.single.command,
        contains("git clone -- 'https://example.com/a.git' 'a'"),
      );
    });

    test('is unavailable without git support, as on iOS', () async {
      const service = GitService(IosRuntime());
      expect(service.isAvailable, isFalse);
      expect(service.status('demo'), throwsA(isA<AppFailure>()));
    });

    test('blank commit messages are rejected', () {
      expect(
        () => GitService(FakeRuntime()).commit('demo', '  '),
        throwsA(isA<AppFailure>()),
      );
    });
  });

  group('editor tabs', () {
    const a = (project: 'p', path: 'a.txt');
    const b = (project: 'p', path: 'b.txt');

    test('opening reuses a tab, closing moves the selection', () {
      final container = ProviderContainer();
      addTearDown(container.dispose);
      final tabs = container.read(openTabsProvider.notifier);
      tabs
        ..open(a)
        ..open(b)
        ..open(a);
      expect(container.read(openTabsProvider).files, [a, b]);
      expect(container.read(openTabsProvider).active, 0);
      tabs
        ..setDirty(a, true)
        ..close(a);
      final state = container.read(openTabsProvider);
      expect(state.files, [b]);
      expect(state.dirty, isEmpty);
      expect(state.active, 0);
    });
  });

  group('files on disk', () {
    late Directory root;
    late LocalWorkspaceRepository repo;

    setUp(() {
      root = Directory.systemTemp.createTempSync('ws_test');
      repo = LocalWorkspaceRepository(() async => root);
    });
    tearDown(() => root.deleteSync(recursive: true));

    test('delete, import and the hidden-folder rule', () async {
      await repo.createProject('p');
      await repo.createFile('p', '', 'a.txt');
      await repo.createDirectory('p', '', 'sub');
      await repo.createFile('p', 'sub', 'b.txt');
      Directory('${root.path}/p/node_modules/x').createSync(recursive: true);
      Directory('${root.path}/p/.git').createSync();

      final outside = File('${root.path}/outside.txt')..writeAsStringSync('hi');
      expect(
        await repo.importFile('p', 'sub', outside.path),
        'sub/outside.txt',
      );
      expect(
        repo.importFile('p', 'sub', outside.path),
        throwsA(isA<AppFailure>()),
      );

      final listed = [for (final e in await repo.listEntries('p')) e.path]
        ..sort();
      expect(listed, ['a.txt', 'sub', 'sub/b.txt', 'sub/outside.txt']);

      await repo.delete('p', 'sub');
      expect([for (final e in await repo.listEntries('p')) e.path], ['a.txt']);
      expect(repo.delete('p', ''), throwsA(isA<AppFailure>()));
      expect(repo.delete('p', '../x'), throwsA(isA<AppFailure>()));
    });

    test('the model store lists, sizes and deletes models', () async {
      final store = ModelStore(() async => root);
      File('${root.path}/m.gguf').writeAsBytesSync(List.filled(100, 1));
      File('${root.path}/n.gguf.part').writeAsBytesSync(List.filled(50, 1));
      // A vision projector is stored but is not a selectable model.
      File('${root.path}/o__mmproj-F16.gguf').writeAsBytesSync([1]);
      expect(await store.installed(), [(file: 'm.gguf', bytes: 100)]);
      expect(await store.usedBytes(), 151);
      expect(await store.pathOf('m.gguf'), '${root.path}/m.gguf');
      expect(await store.pathOf('nope.gguf'), isNull);
      expect(store.fileFor('../evil.gguf'), throwsA(isA<AppFailure>()));
      await store.delete('m.gguf');
      expect(await store.installed(), isEmpty);
    });
  });

  test('chat history round-trips and is capped when stored', () async {
    SharedPreferencesAsyncPlatform.instance =
        InMemorySharedPreferencesAsync.empty();
    final store = PrefsChatHistoryStore();
    expect(await store.load(), isEmpty);
    await store.save([
      for (var i = 0; i < 150; i++)
        ChatMessage(
          id: i,
          role: i.isEven ? ChatRole.user : ChatRole.assistant,
          text: 'm$i',
        ),
    ]);
    final loaded = await store.load();
    expect(loaded.length, lessThanOrEqualTo(100));
    expect(loaded.last.text, 'm149');
    expect(loaded.first.role, ChatRole.user);
  });
}
