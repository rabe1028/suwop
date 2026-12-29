#!/usr/bin/env python3
"""Convert the EmbeddingGemma 2 tokenizer.json into a compact binary for suwop-core.

Usage (from the checkout root):
    uv run --no-project python -m scripts.codegen.generate_gemma_tokenizer IN.json OUT.bin

Binary format (all integers little-endian):
    magic        4 bytes  b"SWGT"
    version      u32      2
    source_sha   32 bytes SHA-256 of the source tokenizer.json
    char_count   u32
    vocab_count  u32
    merge_count  u32
    bytes        256 x u32 id of the byte fallback token
    chars        char_count x u64 (code point << 32 | id), by code point
    starts       (vocab_count + 1) x u32, the merges of a left id are starts[id]..starts[id + 1]
    merges       merge_count x u64 (right id << 40 | rank << 20 | result id), by left and right id

Every table is sorted, so Rust searches it in the file instead of loading the vocabulary.
Tokens of several characters are only ever reached by a merge, which names the result.
"""

import hashlib
import json
import struct
import sys
from itertools import accumulate
from pathlib import Path

MAGIC = b"SWGT"
VERSION = 2
LIMIT = 1 << 20


def convert(source: bytes) -> bytes:
    data = json.loads(source)
    model = data["model"]
    if model["type"] != "BPE" or not model["byte_fallback"] or model["ignore_merges"]:
        raise SystemExit("unsupported model configuration")
    vocab = model["vocab"]
    count = len(vocab)
    tokens = [""] * count
    for token, token_id in vocab.items():
        if token_id >= count or tokens[token_id]:
            raise SystemExit(f"vocab ids are not dense and unique at {token_id}")
        tokens[token_id] = token
    return pack(hashlib.sha256(source).digest(), tokens, model["merges"])


def pack(source_sha: bytes, tokens: list[str], merges: list[tuple[str, str]]) -> bytes:
    if len(tokens) > LIMIT or len(merges) > LIMIT:
        raise SystemExit("token ids and ranks must fit 20 bits")
    vocab = {token: token_id for token_id, token in enumerate(tokens)}
    chars = sorted((ord(token), token_id) for token, token_id in vocab.items() if len(token) == 1)
    results: dict[tuple[int, int], tuple[int, int]] = {}
    for rank, (left, right) in enumerate(merges):
        if left not in vocab or right not in vocab or left + right not in vocab:
            raise SystemExit(f"merge {left!r} + {right!r} has a missing token")
        pair = (vocab[left], vocab[right])
        if pair in results:
            raise SystemExit(f"duplicate merge {left!r} + {right!r}")
        results[pair] = (rank, vocab[left + right])
    starts = [0] * (len(tokens) + 1)
    for left, _ in results:
        starts[left + 1] += 1
    out = bytearray(MAGIC)
    out += struct.pack("<I", VERSION) + source_sha
    out += struct.pack("<III", len(chars), len(tokens), len(results))
    for byte in range(256):
        if f"<0x{byte:02X}>" not in vocab:
            raise SystemExit(f"missing byte fallback token {byte:#04x}")
        out += struct.pack("<I", vocab[f"<0x{byte:02X}>"])
    for char, token_id in chars:
        out += struct.pack("<Q", char << 32 | token_id)
    for start in accumulate(starts):
        out += struct.pack("<I", start)
    for (_, right), (rank, result) in sorted(results.items()):
        out += struct.pack("<Q", right << 40 | rank << 20 | result)
    return bytes(out)


def main() -> None:
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    source = Path(sys.argv[1]).read_bytes()
    Path(sys.argv[2]).write_bytes(convert(source))


if __name__ == "__main__":
    main()
