# EmbeddingGemma 2 tokenizer data

`embeddinggemma2-tokenizer.bin` is a compact binary conversion of the `tokenizer.json`
of `google/embeddinggemma-2` (revision `914f7f89142e33e77833254d9c9b90c3cef7303b`),
licensed under the Apache License 2.0 by Google. This file is a derived work of that
tokenizer: its single characters, byte fallback tokens and BPE merges as sorted tables,
which are searched in the file. The text of longer tokens is left out, because a merge
names its result by id.

Source `tokenizer.json` SHA-256:
`4d777ef5bdc1aa36227abdfb77c3e49e7b9c892d16e1b6bda41c393504828be4` (also stored in the
binary header). Regenerate with `scripts/codegen/generate_gemma_tokenizer.py`; the binary format
is documented in that script's docstring.

# Core ML canary embedding

`embeddinggemma2-coreml-canary.f32` holds 768 little-endian f32 values: the
unprojected embedding of the synthetic image in `EmbeddingCanary.swift`, computed by
the bundled Core ML models (`COREML_MODEL_SHA256`) on an M1 Max Neural Engine. It
must be recorded again whenever the models change:
`SUWOP_RECORD_CANARY=<path> swift test --filter bundledModelsReproduceTheCanary`
with the models from `make coreml-models`.

`embeddinggemma2-coreml-text-canary.f32` contains three 768-component little-endian
f32 vectors, in `TEXT_CANARY_QUERIES` order, before projection. They were
captured on an iPhone 14 Pro (A16) using the full runtime after validating the
existing image canary, with the same model fingerprint and Rust query tokenizer.
The text check validates output compatibility, not which compute unit ran the
models. Regenerate from a known-good reference, not the text-only loader it
is meant to validate, if the model or tokenizer changes.
