enum ThemePreference { system, light, dark }

/// Where chat replies come from.
enum BackendMode { remote, onDevice }

class AppSettings {
  const AppSettings({
    this.baseUrl = '',
    this.model = '',
    this.temperature = 0.7,
    this.theme = ThemePreference.system,
    this.mode = BackendMode.remote,
    this.localModel = '',
    this.thinkingModels = const {},
  });

  static const maxTemperature = 2.0;

  final String baseUrl;
  final String model;
  final double temperature;
  final ThemePreference theme;
  final BackendMode mode;

  /// File name of the selected on-device model; empty if none.
  final String localModel;

  /// On-device models (by file name) that reason before answering. Off by
  /// default: thinking is slow on a phone.
  final Set<String> thinkingModels;

  AppSettings copyWith({
    String? baseUrl,
    String? model,
    double? temperature,
    ThemePreference? theme,
    BackendMode? mode,
    String? localModel,
    Set<String>? thinkingModels,
  }) => AppSettings(
    baseUrl: baseUrl ?? this.baseUrl,
    model: model ?? this.model,
    temperature: temperature ?? this.temperature,
    theme: theme ?? this.theme,
    mode: mode ?? this.mode,
    localModel: localModel ?? this.localModel,
    thinkingModels: thinkingModels ?? this.thinkingModels,
  );
}
