enum ThemePreference { system, light, dark }

class AppSettings {
  const AppSettings({
    this.baseUrl = '',
    this.model = '',
    this.temperature = 0.7,
    this.theme = ThemePreference.system,
  });

  static const maxTemperature = 2.0;

  final String baseUrl;
  final String model;
  final double temperature;
  final ThemePreference theme;

  AppSettings copyWith({
    String? baseUrl,
    String? model,
    double? temperature,
    ThemePreference? theme,
  }) => AppSettings(
    baseUrl: baseUrl ?? this.baseUrl,
    model: model ?? this.model,
    temperature: temperature ?? this.temperature,
    theme: theme ?? this.theme,
  );
}
