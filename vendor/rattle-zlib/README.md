# Vendored: the verified zlib example of Anthropic's Rattle

Source: https://github.com/anthropics/rattle, commit `3237c1496bb7566637d2bacf51c67d8c984d4e56` (2026-12-17), Apache-2.0,
Copyright 2026 Anthropic PBC. See `LICENSE`, `NOTICE` and `licenses/`.

| Here | In upstream |
|---|---|
| `format` | `rattle/examples/zlib/format` (the reference specification and decoder, about 500 lines of code) |
| `lemmas`, `bytes`, `common`, `blocks`, `inflate`, `deflate`, `zip` | `rattle/examples/zlib/<same name>` |
| `codec` | `rattle/examples/zlib/variants/faster` (the "faster algorithm" variant, no inline assembly) |
| `checksum` | `rattle/third_party/adler2/checksum` |

Changes, all packaging: `BUILD.bazel` files removed; symbolic links into `rattle/third_party/` replaced by copies of their targets
(`common/src/{bits,output,tables}.rt`, `inflate/src/tables.rt`, `deflate/src/{lazy,planned}.rt`, `blocks/src/{lengths,spelling}.rt`);
the licenses of those targets copied to `licenses/`. No source or proof file was edited. To update, copy the same paths from a newer commit and
rebuild with `scripts/build.sh`: the proofs are re-checked by the build.
