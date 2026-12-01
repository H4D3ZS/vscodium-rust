import 'package:flutter_test/flutter_test.dart';
import 'package:vscodium_mobile/features/runtime/domain/project_type.dart';
import 'package:vscodium_mobile/features/runtime/domain/run_plan.dart';

void main() {
  group('detectProjectType', () {
    test('recognises each kind from its root files', () {
      expect(
        detectProjectType(['pubspec.yaml', 'lib/a.dart']),
        ProjectType.dart,
      );
      expect(
        detectProjectType(['package.json', 'index.html']),
        ProjectType.node,
      );
      expect(detectProjectType(['main.py']), ProjectType.python);
      expect(detectProjectType(['requirements.txt']), ProjectType.python);
      expect(detectProjectType(['src.c', 'Makefile']), ProjectType.c);
      expect(detectProjectType(['index.html', 'style.css']), ProjectType.web);
      expect(detectProjectType(['notes.txt']), ProjectType.unknown);
      expect(detectProjectType(const []), ProjectType.unknown);
    });

    test('ignores nested files', () {
      expect(
        detectProjectType(['docs/tool.py', 'docs/a.c']),
        ProjectType.unknown,
      );
    });
  });

  group('planRun', () {
    test('python runs main.py and installs missing packages first', () {
      final plan = planRun(ProjectType.python, ['util.py', 'main.py']);
      expect(plan.command, "python3 'main.py'");
      expect(plan.script, contains('apk add'));
      expect(plan.script, endsWith("python3 'main.py'"));
      expect(plan.previewPort, isNull);
    });

    test('flask requirements open a preview on 5000', () {
      final plan = planRun(ProjectType.python, [
        'app.py',
        'requirements.txt',
      ], manifest: 'Flask==3.0');
      expect(plan.previewPort, 5000);
      expect(plan.command, startsWith('pip install -r requirements.txt'));
    });

    test('a vite project runs its dev script and previews on 5173', () {
      final plan = planRun(ProjectType.node, [
        'package.json',
      ], manifest: '{"scripts":{"dev":"vite"},"devDependencies":{"vite":"5"}}');
      expect(plan.command, contains('npm run dev -- --host 0.0.0.0'));
      expect(plan.previewPort, 5173);
    });

    test('a plain node script has no preview', () {
      final plan = planRun(ProjectType.node, [
        'package.json',
      ], manifest: '{"main":"cli.js"}');
      expect(plan.command, "node 'cli.js'");
      expect(plan.previewPort, isNull);
    });

    test('a bad package.json still yields a plan', () {
      expect(
        planRun(ProjectType.node, ['package.json'], manifest: '{').command,
        "node 'index.js'",
      );
    });

    test('web serves the folder and offers a static entry', () {
      final plan = planRun(ProjectType.web, ['index.html']);
      expect(plan.previewPort, 8080);
      expect(plan.staticEntry, 'index.html');
    });

    test('c compiles with clang and quotes the file name', () {
      final plan = planRun(ProjectType.c, ["it's.c"]);
      expect(plan.command, startsWith(r"clang 'it'\''s.c'"));
      expect(plan.packages, contains('clang'));
    });

    test('dart and unknown projects explain why they cannot run', () {
      expect(planRun(ProjectType.dart, ['pubspec.yaml']).script, isNull);
      expect(
        planRun(ProjectType.dart, ['pubspec.yaml']).unsupportedReason,
        isNotNull,
      );
      expect(
        planRun(ProjectType.unknown, const []).unsupportedReason,
        isNotNull,
      );
    });
  });
}
