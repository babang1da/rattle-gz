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

## unpack (xz, tar, zip): code that is ours, and what it follows

`unpack` (`src/unpack_main.rs`, `src/xz/`, `src/inflate/`, `src/tar/`, `src/zip/`, `src/unpack/`, `src/cli_xz.rs`) is MIT-licensed like the rest of our code. It contains no copied source.
It follows public format descriptions and public-domain designs: the `.xz` file format specification (Lasse Collin, public domain), the LZMA SDK's description of the
LZMA/LZMA2 range coder and probability model (Igor Pavlov, public domain), the branch converters of XZ Utils (public domain, 0BSD for newer files), RFC 1951 and RFC 1952, the tar formats of
POSIX.1-2001 and GNU tar, and the PKWARE zip APPNOTE. `unpack` does not use the verified zlib example: its DEFLATE decoder (`src/inflate/`) is its own.

Used for testing and benchmarks, not distributed (downloaded by `bench/fetch-xz-corpora.sh` and `tests/unpack.sh`, never executed as code):
- The test files of [tukaani-project/xz](https://github.com/tukaani-project/xz) (`tests/files`, public domain): data for `tests/xz_official.sh`.
- XZ Utils / liblzma 5.8.1 (public domain and 0BSD), GNU tar (GPL-3.0) and 7-Zip 25.01 (LGPL, a static binary used only as a reference decoder): reference tools on the machine that runs the benchmark.
- The Linux kernel 6.12 source tarball from kernel.org (GPL-2.0, not redistributed) and the Silesia corpus (Sebastian Deorowicz): benchmark inputs.

## Zstandard decoder (`src/zstd/`, `src/cli_zstd.rs`)

Written for this project from [RFC 8878](https://www.rfc-editor.org/rfc/rfc8878) (Collet and Kucherawy, IETF), and MIT-licensed like the rest of our files.
It is **not** a port of any other implementation: no source of libzstd, ruzstd or any other decoder was copied or translated. What is taken from the RFC is data:
the predefined FSE distributions and the literal-length and match-length code tables (RFC 8878, sections 3.1.1.3.2.2 and 3.1.1.3.2.1.1 and appendix A).
The format was designed by Yann Collet and the Zstandard team at Meta; ruzstd by Moritz Borcherding (KillingSpark/zstd-rs, MIT) is the pure-Rust decoder we looked at
before choosing to write our own against the RFC.

Used for testing and benchmarking only, never linked or shipped:

- libzstd (BSD-3-Clause option of its BSD/GPLv2 license, Copyright Meta Platforms, Inc.) as the reference decoder and as the compressor that makes test inputs: through the
  `zstandard` Python package (BSD-3-Clause, Gregory Szorc) and the Debian `zstd` 1.5.7 package that `bench/fetch-zstd-ref.sh` downloads and checks.
- The data files of `tests/` in [facebook/zstd](https://github.com/facebook/zstd) (BSD-3-Clause): `tests/fetch-zstd-tests.sh` downloads them at a pinned commit; they are not redistributed here.
