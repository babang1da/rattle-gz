# What "proved" means for `unpack`

`unpack` is built like `gz`: `scripts/build-unpack.sh` runs the Rattle compiler's `theorem` and `verdict` steps over the whole program and fails if either fails.
The build log (`bin/unpack.build-log`) records the compiler hash and the executable hash. This page says what that does and does not give you.
Read [PROOF.md](PROOF.md) first for the model behind the word.

## What is proved

**The whole executable has no undefined behavior in Rattle's model of x86-64 and Linux**: no out-of-bounds access, no use after free, no data race,
no invalid system call argument. That covers every parser in `unpack`: the LZMA and LZMA2 decoders, the `.xz` container, the BCJ and delta filters,
the DEFLATE decoder, tar, zip and the extractor. The build is `--proved` and it has no handwritten contracts: the compiler proves each array access
in range (or inserts the check that makes it so) for every input.

This is the claim that matters for the story behind this project. The xz backdoor of 2024 (CVE-2024-3094) was hidden in build scripts and binary
test files that the build turned into machine code. A Rattle program has no build scripts, no macros that run code and no `include_bytes`;
`unpack` has no C, no assembler, no generated sources and no binary files in the repository other than test inputs that the build never reads.
(The test files under `tests/` are data. Nothing executes them.)

## What is not proved

- **Functional correctness.** No part of `unpack` is proved to decode the way the xz, tar or zip specifications say. The LZMA2 decoder is written from the
  format description and **tested**: it decodes the 80 official test files of [tukaani-project/xz](https://github.com/tukaani-project/xz/tree/master/tests/files)
  to the same bytes and the same verdict as `xz` 5.8.1, round trips every check type, preset, filter and block layout of `xz` that the tests generate, and is
  fuzzed (`tests/fuzz_unpack.py`). Contrast `gz`, whose deflate stage is proved against a formal specification.
- **The DEFLATE decoder used for tar.gz and zip is `unpack`'s own** (`src/inflate/`), not the verified zlib example that `gz` runs. It is memory-safe in the same model and
  is tested against GNU gzip and python's zlib, but it carries no functional proof. (`gz -d` is the tool for a proved inflate.)
- **The safety policy** (`docs/POLICY.md`) is tested against a corpus of hostile archives (`tests/make_evil.py`), not proved. A hole in it would be a logic error, not a memory error.
- **Panics.** An out-of-range index or an arithmetic overflow in `unpack`'s code aborts the process. That is a crash, not a memory error.
  Fuzzing found no crash or hang (see the README for counts), which is evidence and not a proof.
- **Resource use.** Memory is bounded by the dictionary size (`--max-memory`) and the output by `--max-total`, `--max-ratio` and `--max-output`; those are checks in the code.
- **The compiler and the logic.** Rattle is a research preview that is "not security audited" and "should not be used for deployment or verification of untrusted
  or malicious code". The compiler binary is an unofficial prebuilt one, checked against a second independent build ([TOOLCHAIN.md](TOOLCHAIN.md)).
  An extraction tool that is memory-safe in a model whose own authors say not to trust it with hostile input is a better bet than a C one, not a guarantee.

## How to check

```sh
scripts/build-unpack.sh                 # proved build; prints [unpack verdict] ok, writes bin/unpack.build-log
tests/unpack.sh                         # round trips against xz, the official files, evil archives, fuzzing
```
