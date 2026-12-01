import 'package:flutter_test/flutter_test.dart';
import 'package:vscodium_mobile/features/local_ai/domain/catalog_entries.dart';
import 'package:vscodium_mobile/features/local_ai/domain/model_catalog.dart';

const gb = 1000 * 1000 * 1000;
const gib = 1024 * 1024 * 1024;

CatalogModel byFile(List<CatalogModel> catalog, String part) =>
    catalog.firstWhere((m) => m.file.contains(part));

void main() {
  final catalog = builtInCatalog();

  group('recommendation tiers', () {
    String? pick(num ramGb, [List<CatalogModel>? from]) =>
        recommendedModel(from ?? catalog, (ramGb * gb).round())?.file;

    test('8 GB and up get Qwen3.5-4B IQ4_XS, 12 GB included', () {
      expect(pick(8), 'Qwen3.5-4B-IQ4_XS.gguf');
      expect(pick(7.6), 'Qwen3.5-4B-IQ4_XS.gguf'); // an "8 GB" phone
      expect(pick(12), 'Qwen3.5-4B-IQ4_XS.gguf');
      expect(pick(16), 'Qwen3.5-4B-IQ4_XS.gguf');
    });

    test('smaller devices keep the 1.5B and 3B picks', () {
      expect(pick(6), 'qwen2.5-coder-3b-instruct-q4_k_m.gguf');
      expect(pick(4), 'qwen2.5-coder-1.5b-instruct-q4_k_m.gguf');
      expect(pick(3), 'Llama-3.2-1B-Instruct-Q4_K_M.gguf');
    });

    test('unknown memory suggests nothing and blocks nothing', () {
      expect(recommendedModel(catalog, null), isNull);
      expect(fitFor(byFile(catalog, 'IQ4_XS'), null), ModelFit.tight);
    });

    test("fit follows each model's memory rating", () {
      final iq4 = byFile(catalog, 'IQ4_XS');
      expect(fitFor(iq4, 8 * gb), ModelFit.recommended);
      expect(fitFor(iq4, 6 * gb), ModelFit.tight);
      expect(fitFor(iq4, 4 * gb), ModelFit.tooLarge);
      final q4 = byFile(catalog, 'Q4_K_M.gguf');
      expect(fitFor(q4, 8 * gb), ModelFit.tooLarge);
      expect(fitFor(q4, 10 * gb), ModelFit.tight);
      expect(fitFor(q4, 12 * gb), ModelFit.recommended);
      expect(fitFor(byFile(catalog, 'Q3_K_M'), 6 * gb), ModelFit.recommended);
      final small = byFile(catalog, '1.5b');
      final big = byFile(catalog, '3b-instruct');
      expect(fitFor(small, 4 * gib), ModelFit.recommended);
      expect(fitFor(big, 4 * gib), ModelFit.tooLarge);
      expect(fitFor(big, 8 * gib), ModelFit.recommended);
    });
  });

  group('Qwen3.5-4B entries', () {
    test('sizes, hashes and projector match the Hugging Face tree', () {
      final iq4 = byFile(catalog, 'IQ4_XS');
      expect(iq4.repo, 'unsloth/Qwen3.5-4B-GGUF');
      expect(iq4.bytes, 2477053088);
      expect(byFile(catalog, 'Q4_K_M.gguf').bytes, 2740937888);
      expect(byFile(catalog, 'Q3_K_M').bytes, 2293388448);
      expect(byFile(catalog, 'Q3_K_M').lowQuality, isTrue);
      expect(iq4.projector!.file, 'mmproj-F16.gguf');
      expect(iq4.projector!.bytes, 672423616);
      expect(iq4.projectorFile, 'unsloth__Qwen3.5-4B-GGUF__mmproj-F16.gguf');
      expect(projectorFileFor(iq4.file), iq4.projectorFile);
      expect(projectorFileFor('qwen2.5-coder-3b-instruct-q4_k_m.gguf'), isNull);
    });

    test('every entry is a hashed GGUF on Hugging Face', () {
      for (final model in catalog) {
        expect(model.file, endsWith('.gguf'));
        expect(model.sha256, hasLength(64));
        expect(model.url.host, 'huggingface.co');
        expect(model.bytes, lessThan(2.8 * gb));
      }
    });
  });

  group('fine-tune slot', () {
    test('is hidden while the constant is empty', () {
      expect(fineTuneRepo, isEmpty);
      expect(fineTuneEntry(), isNull);
      expect(catalog.any((m) => m.title.contains('Phone Coder')), isFalse);
      // One value alone is not enough.
      expect(builtInCatalog(fineTuneRepo: 'a/b'), hasLength(catalog.length));
    });

    test('appears first and becomes the 8 GB+ default once configured', () {
      final withTune = builtInCatalog(
        fineTuneRepo: 'owner/Phone-Coder-GGUF',
        fineTuneFile: 'Phone-Coder-IQ4_XS.gguf',
      );
      expect(withTune.first.title, contains('Phone Coder'));
      expect(withTune.first.bytes, isNull); // read from the Hub on download
      for (final ram in [8, 12]) {
        expect(
          recommendedModel(withTune, ram * gb)!.file,
          'Phone-Coder-IQ4_XS.gguf',
        );
      }
      // Under 8 GB nothing changes.
      expect(
        recommendedModel(withTune, 6 * gb)!.file,
        'qwen2.5-coder-3b-instruct-q4_k_m.gguf',
      );
    });
  });
}
