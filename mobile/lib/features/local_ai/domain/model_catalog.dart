/// A GGUF file on Hugging Face. Repo, file name, size and sha256 were read
/// from the Hugging Face tree API (`/api/models/<repo>/tree/main`).
class CatalogModel {
  const CatalogModel({
    required this.title,
    required this.repo,
    required this.file,
    required this.bytes,
    required this.sha256,
  });

  final String title;
  final String repo;
  final String file;
  final int bytes;
  final String sha256;

  Uri get url => Uri.https('huggingface.co', '/$repo/resolve/main/$file');

  /// Weights plus KV cache and runtime overhead, as a share of file size.
  int get neededRamBytes => (bytes * 1.3).round();
}

enum ModelFit { recommended, tight, tooLarge }

/// Only the weights-plus-cache estimate is compared with half of the RAM,
/// because the OS and other apps keep the rest. Unknown RAM is [ModelFit.tight].
ModelFit fitFor(CatalogModel model, int? ramBytes) {
  if (ramBytes == null) return ModelFit.tight;
  final usable = ramBytes * 0.5;
  if (model.neededRamBytes <= usable * 0.8) return ModelFit.recommended;
  return model.neededRamBytes <= usable ? ModelFit.tight : ModelFit.tooLarge;
}

const modelCatalog = <CatalogModel>[
  CatalogModel(
    title: 'Qwen2.5-Coder 1.5B Instruct (Q4_K_M)',
    repo: 'Qwen/Qwen2.5-Coder-1.5B-Instruct-GGUF',
    file: 'qwen2.5-coder-1.5b-instruct-q4_k_m.gguf',
    bytes: 1117320768,
    sha256: 'cc324af070c2ecbfd324a30884d2f951a7ff756aba85cb811a6ec436933bb046',
  ),
  CatalogModel(
    title: 'Qwen2.5-Coder 3B Instruct (Q4_K_M)',
    repo: 'Qwen/Qwen2.5-Coder-3B-Instruct-GGUF',
    file: 'qwen2.5-coder-3b-instruct-q4_k_m.gguf',
    bytes: 2104932800,
    sha256: '724fb256bec1ff062b2f65e4569e871ad2e95ab2a3989723d1769c54294730b7',
  ),
  CatalogModel(
    title: 'Llama 3.2 1B Instruct (Q4_K_M)',
    repo: 'bartowski/Llama-3.2-1B-Instruct-GGUF',
    file: 'Llama-3.2-1B-Instruct-Q4_K_M.gguf',
    bytes: 807694464,
    sha256: '6f85a640a97cf2bf5b8e764087b1e83da0fdb51d7c9fab7d0fece9385611df83',
  ),
  CatalogModel(
    title: 'Llama 3.2 3B Instruct (Q4_K_M)',
    repo: 'bartowski/Llama-3.2-3B-Instruct-GGUF',
    file: 'Llama-3.2-3B-Instruct-Q4_K_M.gguf',
    bytes: 2019377696,
    sha256: '6c1a2b41161032677be168d354123594c0e6e67d2b9227c84f296ad037c728ff',
  ),
  CatalogModel(
    title: 'Gemma 3 1B Instruct (Q4_K_M)',
    repo: 'unsloth/gemma-3-1b-it-GGUF',
    file: 'gemma-3-1b-it-Q4_K_M.gguf',
    bytes: 806058272,
    sha256: '8270790f3ab69fdfe860b7b64008d9a19986d8df7e407bb018184caa08798ebd',
  ),
];
