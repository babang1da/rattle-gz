#!/usr/bin/env bash
# Downloads the data files of facebook/zstd tests/ (golden decompression, error and compression files, dictionaries) at a
# pinned commit into DIR. They are data only: nothing here is executed. Usage: tests/fetch-zstd-tests.sh DIR
set -euo pipefail
d=${1:?usage: fetch-zstd-tests.sh DIR}
sha=6b69fd7c7df1e3568d25217e1f1ca14e128c5718
mkdir -p "$d/golden-decompression" "$d/golden-decompression-errors" "$d/golden-compression" "$d/golden-dictionaries" "$d/dict-files"
get() { curl -fsSL --retry 3 -o "$d/$1" "https://raw.githubusercontent.com/facebook/zstd/$sha/tests/$1"; }
for f in block-128k.zst empty-block.zst rle-first-block.zst zeroSeq_2B.zst; do get golden-decompression/$f; done
for f in huf_weights_symbol12.zst huf_weights_symbol20.zst off0.bin.zst truncated_fse_huffman_weights.zst truncated_fse_sequence_table.zst truncated_huff_state.zst zeroSeq_extraneous.zst; do get golden-decompression-errors/$f; done
for f in PR-3517-block-splitter-corruption-test http huffman-compressed-larger large-literal-and-match-lengths; do get golden-compression/$f; done
get golden-dictionaries/http-dict-missing-symbols
get dict-files/zero-weight-dict
echo "fetched zstd test data at $sha into $d"
