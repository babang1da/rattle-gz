# Third-party material and credit

gz is MIT-licensed (`LICENSE`) for the files that are ours: `src/`, `crates/gzcore/`, `scripts/`, `tests/`, `bench/`, `docs/`.
The deflate and inflate engines it runs are **not ours**.

## The verified zlib example of Anthropic's Rattle (Apache-2.0)

`vendor/rattle-zlib/` holds the crates of `rattle/examples/zlib` from [anthropics/rattle](https://github.com/anthropics/rattle)
at commit `3237c1496bb7566637d2bacf51c67d8c984d4e56`, Copyright 2026 Anthropic PBC, under the Apache License 2.0
(`vendor/rattle-zlib/LICENSE`). That is the work that makes gz what it is: a compact reference specification of RFC 1950/1951,
a decoder and an encoder proved against it, and the performance tuning. gz adds the gzip container, the command line and the build.
Credit to the authors of the example, and of the [lean-zip experiment](https://leodemoura.github.io/static/etaps2026/#/1) that it follows.

The files are unmodified apart from these packaging changes (see `vendor/rattle-zlib/README.md`): the Bazel `BUILD.bazel` files were
left out, symbolic links to files of Rattle's `third_party/` were replaced by copies of their targets, and two crates were renamed by
directory only (`variants/faster` is `codec`, `third_party/adler2/checksum` is `checksum`). `vendor/rattle-zlib/NOTICE` is Anthropic's
notice file, kept whole as the license asks.

## Code in that example that follows other projects

Anthropic's `NOTICE` (kept whole in `vendor/rattle-zlib/NOTICE`, and the authority) lists these; this table is a summary of the ones in the crates gz uses. Their licenses are in `vendor/rattle-zlib/licenses/`:

| Where | Origin | License |
|---|---|---|
| `common/src/bits.rt`, `inflate/src/tables.rt` | fdeflate (and `bits.rt` close to zlib-rs) | MIT or Apache-2.0; zlib-rs: Zlib |
| `deflate/src/lazy.rt`, `blocks/src/spelling.rt` | libdeflate, Copyright 2016 Eric Biggers | MIT |
| `deflate/src/planned.rt` | zstd, Copyright (c) Meta Platforms, Inc. | BSD (the BSD option of BSD/GPLv2) |
| `common/src/output.rt` | zlib-ng | Zlib |
| `common/src/tables.rt` | zlib, Copyright (C) 1995-2026 Jean-loup Gailly and Mark Adler | Zlib |
| `blocks/src/lengths.rt` | image-webp, miniz_oxide, libdeflate | MIT / Apache-2.0 |
| `blocks/src/third_party/zopfli` | zopfli, Copyright 2011 Google Inc. | Apache-2.0 |
| `checksum/` | adler2, Copyright (C) Jonas Schievink | 0BSD, MIT or Apache-2.0 |
| everything, in outline | lean-zip, Copyright 2026 Kim Morrison | Apache-2.0 |

## Tools used, not distributed

- The Rattle compiler (Apache-2.0, `anthropics/rattle`): `docs/TOOLCHAIN.md`.
- Benchmarks only: GNU gzip (GPL-3.0), pigz 2.8 and zlib 1.3.1 (Zlib license), libdeflate 1.27 (MIT). `bench/build-refs.sh` downloads and builds
  them on your machine; none of them is part of gz.
- Corpora are downloaded from their official sources by `bench/fetch-corpora.sh` and are not redistributed: Silesia (Sebastian Deorowicz),
  enwik8 (Matt Mahoney), GitHub event JSON (json-iterator/test-data), an nginx log (elastic/examples), and the Rattle source tree.
