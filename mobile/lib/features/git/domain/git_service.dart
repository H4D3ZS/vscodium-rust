import '../../../core/domain/app_failure.dart';
import '../../runtime/domain/runtime.dart';
import '../../runtime/domain/shell_quote.dart';

/// Git through the runtime's own `git`, installed on first use. There is no
/// terminal for the user, so prompts are disabled: a push that needs
/// credentials fails with git's message instead of hanging.
class GitService {
  const GitService(this._runtime);

  final Runtime _runtime;

  static const _setup =
      'export GIT_TERMINAL_PROMPT=0; '
      'command -v git >/dev/null || apk add --no-progress git || exit 1; ';

  bool get isAvailable => _runtime.capabilities.git;

  Future<String> status(String project) =>
      _git(project, 'git status --short --branch');

  Future<String> commit(String project, String message) {
    final text = message.trim();
    if (text.isEmpty) throw const AppFailure('Write a commit message.');
    return _git(
      project,
      'git add -A && git -c user.name="$_name" -c user.email="$_email" '
      'commit -m ${shellQuote(text)}',
    );
  }

  Future<String> push(String project) => _git(project, 'git push');

  Future<String> pull(String project) => _git(project, 'git pull --ff-only');

  /// Clones [url] into a new project folder named [name].
  Future<String> clone(String url, String name) =>
      _git('', 'git clone -- ${shellQuote(url)} ${shellQuote(name)}');

  static const _name = 'VSCodium Mobile';
  static const _email = 'mobile@localhost';

  Future<String> _git(String project, String command) async {
    if (!isAvailable) {
      throw const RuntimeUnsupported(
        'Git is not available on this device yet.',
      );
    }
    final result = await _runtime.exec(
      '$_setup$command 2>&1',
      project: project,
    );
    final output = result.output.trim();
    if (result.exitCode != 0) {
      throw AppFailure(
        output.isEmpty ? 'git failed (${result.exitCode}).' : output,
      );
    }
    return output;
  }
}
