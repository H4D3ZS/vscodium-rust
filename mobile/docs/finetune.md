# Fine-tuning Qwen3.5-4B into the phone coder

Goal: a coding model that runs on 8 GB phones through the app's llama.cpp
engine. Base: `Qwen/Qwen3.5-4B` (Apache-2.0, architecture `qwen3_5`). It is a
vision-language model, so the fine-tune keeps the vision tower untouched.

Sources used below (read 2026-12-01; re-check before a run, Qwen3.5 support
is new and moving):

- Unsloth, Qwen3.5 fine-tuning guide: <https://unsloth.ai/docs/models/qwen3.5/fine-tune>
- Unsloth, Qwen3.5 run guide (thinking switch, mmproj): <https://unsloth.ai/docs/models/qwen3.5>
- Unsloth, saving to GGUF: <https://unsloth.ai/docs/basics/inference-and-deployment/saving-to-gguf>
- Qwen3.5-4B model card: <https://huggingface.co/Qwen/Qwen3.5-4B>

## 1. Set up

Qwen3.5 needs `transformers` v5 (Unsloth selects it by default, except on
Colab). The first run is slow because the model uses custom Mamba Triton
kernels that compile on first use.

```sh
pip install --upgrade --force-reinstall --no-cache-dir unsloth unsloth_zoo
```

Unsloth's numbers for bf16 LoRA on the 4B: about 10 GB of VRAM. They advise
against 4-bit QLoRA for Qwen3.5 (larger than usual quantization error), so
load in 16-bit.

## 2. Train a LoRA on the language layers only

A coder needs new text behaviour, not new vision behaviour. Unsloth lets you
choose which parts to adapt (`FastVisionModel.get_peft_model`), so switch the
vision layers off. That also keeps the published `mmproj-F16.gguf` valid for
the model, because the part that feeds it is unchanged.

```python
from unsloth import FastVisionModel

model, tokenizer = FastVisionModel.from_pretrained(
    "Qwen/Qwen3.5-4B",
    max_seq_length = 8192,
    load_in_4bit = False,   # no QLoRA on Qwen3.5
    load_in_16bit = True,
)
model = FastVisionModel.get_peft_model(
    model,
    finetune_vision_layers     = False,  # text-only: leave the vision tower alone
    finetune_language_layers   = True,
    finetune_attention_modules = True,
    finetune_mlp_modules       = True,
    r = 16, lora_alpha = 16, lora_dropout = 0, bias = "none",
    random_state = 3407,
    target_modules = "all-linear",
)
```

Train with `trl.SFTTrainer` as in Unsloth's text recipe. Start with
`max_seq_length` of 2048 to see it work, then raise it (below).

## 3. Data: short, non-thinking answers

The app runs the model with thinking **off** by default, because thinking is
slow on a phone. Train for that:

- Use direct-answer samples, or at most short reasoning. Unsloth notes that
  to preserve reasoning ability you should keep at least 75 percent
  reasoning-style examples; since this model is meant to answer directly, you
  can leave reasoning out entirely and accept that thinking mode gets weaker.
- Sequence length 4k to 8k. The app's context window is 8192 on devices with
  8 GB or more and 4096 below, and chat history plus an attached file share
  it, so most samples should be well under 4k tokens.
- Typical content: write or edit a function from an instruction, explain or fix
  a snippet that is pasted in, short diffs, one file at a time.
- Format samples with the **base chat template** (`tokenizer.apply_chat_template`),
  never a hand-made one. The app does not build a prompt itself: llama.cpp
  applies the template embedded in the GGUF. Unsloth flags a wrong chat
  template or EOS token as the most common reason a model works in training
  and fails elsewhere. For non-thinking samples, render them the way the
  template does with `enable_thinking=False` so training matches inference.

## 4. Export

1. Merge to 16-bit (needed to make the GGUF):

   ```python
   model.save_pretrained_merged("merged_model", tokenizer, save_method = "merged_16bit")
   ```

2. Convert and quantize. The default in the app is **IQ4_XS**, but Unsloth's
   `save_pretrained_gguf` does not list `iq4_xs` among its supported
   `quantization_method` values (it offers `q4_k_m`, `q3_k_m`, `q8_0`, `f16`,
   `iq2_xxs`, `iq2_xs`, `iq3_xxs` and others). So export 16-bit GGUF with
   Unsloth, then quantize with llama.cpp:

   ```python
   model.save_pretrained_gguf("gguf_out", tokenizer, quantization_method = "f16")
   ```

   ```sh
   # llama.cpp must be recent enough to know the qwen3_5 architecture
   ./llama-quantize gguf_out/model-f16.gguf Phone-Coder-IQ4_XS.gguf IQ4_XS
   # also build the 12 GB tier
   ./llama-quantize gguf_out/model-f16.gguf Phone-Coder-Q4_K_M.gguf Q4_K_M
   ```

   Low-bit i-quants such as IQ4_XS lose less quality with an importance matrix:
   run `llama-imatrix` on a few hundred code samples and pass
   `--imatrix imatrix.dat` to `llama-quantize`.

   `save_pretrained_gguf(..., quantization_method = "q4_k_m")` is fine if you
   only want the Q4_K_M file.

3. Check it before publishing: run `llama-cli -m Phone-Coder-IQ4_XS.gguf` with
   `--chat-template-kwargs '{"enable_thinking":false}'` and compare to the base
   model on a few prompts. Then load it in the app through Add model (below).

## 5. Publish and wire it into the app

1. Upload the GGUF files to a Hugging Face repo (for example with
   `huggingface-cli upload your-name/Qwen3.5-4B-Phone-Coder-GGUF . .`). Copy
   Unsloth's license note (Apache-2.0 base) into the model card.
2. Optional: try it first without a release. In the app open Settings,
   On-device, Add model, give the repo and file name (or a direct https link,
   and a sha256 if you have one). The app reads size and sha256 from the Hub.
3. Make it the default. Edit one file,
   `mobile/lib/features/local_ai/domain/catalog_entries.dart`, and set both
   constants:

   ```dart
   const fineTuneRepo = 'your-name/Qwen3.5-4B-Phone-Coder-GGUF';
   const fineTuneFile = 'Phone-Coder-IQ4_XS.gguf';
   ```

   While either is empty the entry is hidden. Once set, "Qwen3.5-4B Phone Coder
   (community fine-tune)" appears first in the model list, and it is the
   default for devices with 8 GB or more. Its size and sha256 are read from the
   Hub when someone downloads it, so nothing else needs editing.

## Notes

- Vision: the app can download `mmproj-F16.gguf` from
  `unsloth/Qwen3.5-4B-GGUF` and use it with any of these models for
  screenshots. Because step 2 trains the language layers only, that projector
  stays compatible, but check one image prompt before relying on it.
- Thinking: Qwen3.5 0.8B, 2B, 4B and 9B ship with reasoning off by default
  according to Unsloth's run guide, and it is switched with the chat-template
  option `enable_thinking`. The app sets that option from its per-model
  Thinking switch (off by default).
- Ollama cannot load Qwen3.5 GGUFs while the vision projector is a separate
  file (Unsloth's note); the app and llama.cpp can.
