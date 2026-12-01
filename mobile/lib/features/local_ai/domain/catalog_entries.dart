import 'model_catalog.dart';

/// The owner's published fine-tune. While [fineTuneRepo] or [fineTuneFile] is
/// empty the entry is hidden. Set both (for example
/// `'someone/Qwen3.5-4B-Phone-Coder-GGUF'` and `'...-IQ4_XS.gguf'`) and it
/// appears and becomes the default for devices with 8 GB or more. Size and
/// sha256 are read from the Hugging Face tree API when it is downloaded.
const fineTuneRepo = '';
const fineTuneFile = '';

CatalogModel? fineTuneEntry({
  String repo = fineTuneRepo,
  String file = fineTuneFile,
}) => repo.isEmpty || file.isEmpty
    ? null
    : CatalogModel(
        title: 'Qwen3.5-4B Phone Coder (community fine-tune)',
        repo: repo,
        file: file,
        minRamGb: 8,
        priority: 2,
        supportsThinking: true,
      );

/// The built-in models, preceded by the fine-tune when it is configured.
List<CatalogModel> builtInCatalog({
  String fineTuneRepo = fineTuneRepo,
  String fineTuneFile = fineTuneFile,
}) => [?fineTuneEntry(repo: fineTuneRepo, file: fineTuneFile), ..._models];

/// The local file name of the vision projector for [modelFile], or null when
/// that model has none.
String? projectorFileFor(String modelFile) {
  for (final model in builtInCatalog()) {
    if (model.file == modelFile) return model.projectorFile;
  }
  return null;
}

const _qwen35Repo = 'unsloth/Qwen3.5-4B-GGUF';
const _qwen35Projector = ProjectorSpec(
  file: 'mmproj-F16.gguf',
  bytes: 672423616,
  sha256: 'cd88edcf8d031894960bb0c9c5b9b7e1fea6ebee02b9f7ce925a00d12891f864',
);

const _models = <CatalogModel>[
  CatalogModel(
    title: 'Qwen3.5-4B (IQ4_XS), default for 8 GB+',
    repo: _qwen35Repo,
    file: 'Qwen3.5-4B-IQ4_XS.gguf',
    bytes: 2477053088,
    sha256: '658a9e7e406deb06d0179755e3c14f6a82915a4be4962a2f92a64d948d2e572f',
    minRamGb: 8,
    priority: 1,
    supportsThinking: true,
    projector: _qwen35Projector,
  ),
  CatalogModel(
    title: 'Qwen3.5-4B (Q4_K_M), for 12 GB+',
    repo: _qwen35Repo,
    file: 'Qwen3.5-4B-Q4_K_M.gguf',
    bytes: 2740937888,
    sha256: '00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4',
    minRamGb: 12,
    supportsThinking: true,
    projector: _qwen35Projector,
  ),
  CatalogModel(
    title: 'Qwen3.5-4B (Q3_K_M), 6 GB option, lower quality',
    repo: _qwen35Repo,
    file: 'Qwen3.5-4B-Q3_K_M.gguf',
    bytes: 2293388448,
    sha256: 'd6981ab4d77ba712b48ef69d69042d75b5e39b9dce5fb5a5b054fd08e06afb95',
    minRamGb: 6,
    lowQuality: true,
    supportsThinking: true,
    projector: _qwen35Projector,
  ),
  CatalogModel(
    title: 'Qwen2.5-Coder 1.5B Instruct (Q4_K_M)',
    repo: 'Qwen/Qwen2.5-Coder-1.5B-Instruct-GGUF',
    file: 'qwen2.5-coder-1.5b-instruct-q4_k_m.gguf',
    bytes: 1117320768,
    sha256: 'cc324af070c2ecbfd324a30884d2f951a7ff756aba85cb811a6ec436933bb046',
    minRamGb: 4,
  ),
  CatalogModel(
    title: 'Qwen2.5-Coder 3B Instruct (Q4_K_M)',
    repo: 'Qwen/Qwen2.5-Coder-3B-Instruct-GGUF',
    file: 'qwen2.5-coder-3b-instruct-q4_k_m.gguf',
    bytes: 2104932800,
    sha256: '724fb256bec1ff062b2f65e4569e871ad2e95ab2a3989723d1769c54294730b7',
    minRamGb: 6,
  ),
  CatalogModel(
    title: 'Llama 3.2 1B Instruct (Q4_K_M)',
    repo: 'bartowski/Llama-3.2-1B-Instruct-GGUF',
    file: 'Llama-3.2-1B-Instruct-Q4_K_M.gguf',
    bytes: 807694464,
    sha256: '6f85a640a97cf2bf5b8e764087b1e83da0fdb51d7c9fab7d0fece9385611df83',
    minRamGb: 3,
  ),
  CatalogModel(
    title: 'Llama 3.2 3B Instruct (Q4_K_M)',
    repo: 'bartowski/Llama-3.2-3B-Instruct-GGUF',
    file: 'Llama-3.2-3B-Instruct-Q4_K_M.gguf',
    bytes: 2019377696,
    sha256: '6c1a2b41161032677be168d354123594c0e6e67d2b9227c84f296ad037c728ff',
    minRamGb: 6,
  ),
  CatalogModel(
    title: 'Gemma 3 1B Instruct (Q4_K_M)',
    repo: 'unsloth/gemma-3-1b-it-GGUF',
    file: 'gemma-3-1b-it-Q4_K_M.gguf',
    bytes: 806058272,
    sha256: '8270790f3ab69fdfe860b7b64008d9a19986d8df7e407bb018184caa08798ebd',
    minRamGb: 3,
  ),
];
