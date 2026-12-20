# Zstandard in `unpack`: a memory-safe `zstd -d` and `.tar.zst` extractor

Zstandard is what the Linux kernel, Arch and Fedora packages, browsers (`Content-Encoding: zstd`) and many databases use. Its decoders are C, and C decoders have had
memory bugs: 7-Zip's Zstandard decoder had a remote-code-execution bug in 2024 (CVE-2024-11477). This decoder is written in [Rattle](https://github.com/anthropics/rattle),
built with `--proved`, and the build checks that the whole executable has **no undefined behavior in Rattle's model of x86-64 Linux** (no out-of-bounds access, no use after free, no data race).
It is a decoder only: there is no compressor.

## Use

```sh
unpack zstd -d FILE.zst              # writes FILE (keeps FILE.zst, like zstd)
unpack zstd -dc FILE.zst > FILE      # to standard output
unpack zstd -t FILE.zst              # integrity test (content checksums are verified)
unpack zstd -l FILE.zst              # frames, sizes, ratio, check
unpack ARCHIVE.tar.zst -C DIR        # safe extraction: same policy as tar, tar.gz, tar.xz, zip (docs/POLICY.md)
gz --format zstd -d FILE.zst         # the same decoder inside gz
```

Called as `zstd`, `unzstd` or `zstdcat` (a link to `unpack`), it takes the options of the zstd command line that matter for decompression:

| option | meaning |
|---|---|
| `-d`, `-c`, `-k`, `-f`, `-t`, `-l`, `-q`, `-v`, `-o FILE` | as in zstd (`-k` is the default; `--rm` removes the input after success) |
| `-D FILE` | dictionary: a file made by `zstd --train` (with the `0xEC30A437` magic) or any raw content file |
| `--long[=N]` | accept windows up to 2^N bytes (default and without the option: 27 = 128 MiB, as zstd; at most 31) |
| `--memory=SIZE` | accept windows up to SIZE bytes |
| `--max-output=SIZE` | stop with an error when the output would be larger (decompression bombs) |

Compression (`zstd` without `-d`) is not implemented and says so. Legacy formats (zstd before v0.8, magic `0xFD2FB522` to `0xFD2FB527`) are not decoded.

## Limits for untrusted input

- **Window.** A frame states the window it needs (up to 3.75 TiB in the format). It is checked before any memory is allocated and refused with `Frame requires too much memory for decoding`
  above the limit (128 MiB by default, `--long` or `--memory` to raise it; in `unpack ARCHIVE`, `--max-memory` bounds it and the decoder uses about 1.5 times the window).
  The buffer grows only as output is produced, and a frame that declares its content size never gets a bigger one.
- **Output.** `--max-output` (and in `unpack`, `--max-total`, `--max-file`, `--max-ratio`) stop the decoder before the offending block is written.
- **Lengths.** Every block, literal, sequence and table size is checked against the block (at most 128 KiB), the window and the data that exists; a match may not reach before the start of the window.
- **Checksums and sizes.** The XXH64 content checksum and the declared content size are verified at the end of each frame.
- **Panics.** An arithmetic overflow aborts the program (a crash, not a memory error). Fuzzing found none (see below); it is evidence, not a proof.

## What is decoded

Everything in [RFC 8878](https://www.rfc-editor.org/rfc/rfc8878): frame headers (single-segment, window descriptor, dictionary ID, content size), raw / RLE / compressed blocks, literals (raw, RLE, Huffman with
1 and 4 streams, tree-less reuse), sequences with FSE tables (predefined, RLE, compressed, repeat), repeat offsets, content checksums, skippable frames, concatenated frames, dictionaries (content
and entropy tables, repeat offsets, dictionary ID check).

It is a little stricter than libzstd in two ways, on input that no encoder produces: a Huffman stream that does not use all of its bits, or whose last byte is zero, is refused (libzstd's 4-stream fast path accepts both);
and the reserved bit of the sequence modes byte must be zero. Valid files from any conformant encoder are accepted.
Where the reference accepts a file that unpack refuses, that is on purpose; the opposite (unpack accepts, reference refuses) would be a bug, and the fuzzer looks for it.

## Speed

Single thread, output to `/dev/null`, against the reference C `zstd -d` 1.5.7 (Debian build), the same file for both, best of 5, on a shared 8-core AMD EPYC server (load 3 to 6; each decoder pinned to its own CPU).
**unpack takes 1.45x the time of the C decoder on average (geometric mean over 16 files), 1.82x at worst, 1.15x at best.** It is slower than libzstd, which is hand-tuned C with assembly for Huffman, and does not try to beat it;
the aim was to stay within 2x. Peak memory is the same for ordinary frames and about 1.5x the window for `--long=27` frames (194 MB against 133 MB). Full table, with compressed sizes: [bench/ZSTD-RESULTS.md](../bench/ZSTD-RESULTS.md).
Level 22 was measured on Silesia only (it compresses at about 1 MB/s); the other corpora were tested for identity at level 22 but not timed.

![unpack zstd -d against zstd -d](img/zstd-hero.png)

Reproduce: `bench/fetch-zstd-ref.sh DIR` (reference zstd, checksum-pinned), `bench/fetch-corpora.sh DATA` plus the Linux tar (see bench/README.md), then `bench/zstd_bench.py DATA bin/unpack DIR/zstd`.

## What is proved, and what is not

Same as for the rest of `unpack` ([PROOF-UNPACK.md](PROOF-UNPACK.md); `scripts/build-unpack.sh` runs the compiler's theorem and verdict steps and fails if either fails):

- **Proved:** the whole `unpack` executable, including every line of the Zstandard decoder, has no undefined behavior in Rattle's model. There are no hand-written contracts in the decoder:
  the compiler proves each array access in range (or inserts the check that makes it so) for every input.
- **Not proved:** that the decoder decodes the way RFC 8878 says. There is no formal specification of Zstandard in Rattle's logic here, so this is **tested**, not proved: see below.
  A decoder could be memory-safe and still produce wrong bytes; the content checksum is the guard against that for files that carry one.
- **Not proved:** termination or absence of panics, and the Rattle compiler itself (a research preview, "not security audited"; see [TOOLCHAIN.md](TOOLCHAIN.md)).

## Tests

All of this is in the repository and runs from `tests/`:

- `tests/zstd_test.py`: the golden files of the zstd project's own test suite (decompression, decompression errors, compression inputs, dictionaries; fetched by `tests/fetch-zstd-tests.sh` at a pinned commit),
  those inputs at 28 levels, a sweep of strategies, window logs, target lengths and minimum matches, trained and raw dictionaries, several frames, skippable frames, empty input, truncation, window and output limits. Every case is
  decoded by the reference libzstd and by unpack and the bytes must be identical (or both must refuse).
- `tests/zstd_corpus.sh`: Silesia, enwik8 and the first 300 MiB of the Linux 6.12 source tar, compressed by the real `zstd` 1.5.7 command line at levels 1, 3, 5, 9, 12, 15, 19, with `--long=27`, and `--ultra -22`; the output must be byte-identical (SHA-256), `-t` must pass, and file-to-file mode must work.
- `tests/fuzz_zstd.py`: differential fuzzing against libzstd. Valid frames with random settings (levels, strategies, windows, checksums, dictionaries, several frames) are mutated (bit flips, header flips, truncation, splices, inserted and deleted bytes);
  unpack must exit with 0 or 1 (never a panic or a hang) and agree with libzstd.
- `tests/zstd_unpack_test.py`: every hostile tar of `tests/make_evil.py` compressed as `.tar.zst` gives the same verdict, records and extracted tree as the plain `.tar`; a 1 GiB bomb is stopped by the ratio limit.

Not done: `decodecorpus` (the zstd project's random-frame generator, a C program: there is no C compiler on the build host), and fuzzing with coverage guidance.

## Correctness results of the last run

- `tests/zstd_test.py`: 224 checks, 0 failed (golden files of the zstd project, 28 levels of its inputs, 72 strategy/window/target-length combinations, 5 minimum-match sizes, dictionaries, frame layouts, limits, `gz --format zstd`).
- `tests/zstd_corpus.sh`: 42 compress-and-compare runs, 0 failed: Silesia, enwik8 and the first 300 MiB of Linux 6.12 at zstd levels 1, 3, 5, 9, 12, 15, 19, `-3 --long=27`, `-19 --long=27`, `--ultra -22`, `--ultra -22 --long=27`, `-3 --no-check`, `-3 --zstd=wlog=18` (as run; byte-identical SHA-256, `-t` passes, file-to-file mode).
- `tests/fuzz_zstd.py`: 90,000 mutated frames (seeds 21 to 26) with no crash, panic or hang and no disagreement with libzstd, except about 1% of cases (a Huffman stream whose bits are not all used, or whose last byte is zero) where unpack refuses and libzstd's fast path accepts: a documented strictness.
  An earlier 15,000-case run found the one real difference (libzstd refuses a set reserved bit in the sequence modes byte, we ignored it); it is fixed and tested.
- `tests/zstd_unpack_test.py`: 26 hostile tars give the same verdicts as `.tar.zst`; a 1 GiB zeros bomb is stopped by the ratio limit.
- Proofs: `scripts/build-unpack.sh` and `scripts/build.sh` both end with `verdict ok` (about 2 and 9 minutes).

