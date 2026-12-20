# What "proved" means here

gz is built with Rattle's `--proved` verdict. This page says what that covers, what it does not, and how to look for yourself.
The short version: **the deflate decoder (and encoder) that gz runs is proved against a small formal specification, and the whole
executable is proved free of undefined behavior in Rattle's model of x86-64 Linux. The gzip framing, the CRC-32 and the command line
are ordinary tested code.**

## What is proved

| Claim | Where it is stated | How strong |
|---|---|---|
| `inflate(input, out)` returns `Ok((n, used))` only when the reference decoder `twin.inflate` produces exactly `out[..n]` and leaves exactly `input[used..]`; returns `Invalid` only when the reference rejects the stream; returns `TooSmall` only when the output really needs more room. | `vendor/rattle-zlib/common/specs/Claims.antt` (`Inflates`), contract of `inflate` in `vendor/rattle-zlib/codec/src/lib.rt` | Functional correctness against the specification, for every input. The crate is `#![total]`: it cannot panic and always terminates, except by running out of heap or stack. |
| `deflate(data, level, out)` writes a stream that the reference decoder decodes to exactly `data`, followed by any bytes, and is no longer than stored blocks. | `Claims.antt` (`Deflated`), contract of `deflate` in `codec/src/lib.rt` | Functional correctness of the encoder's output (not of its ratio or speed). |
| gz's `gzcore::deflate` passes that on: its result is a stream that the reference decodes to the input. | `crates/gzcore/src/lib.rt`, proof in `crates/gzcore/proofs/Lib.antt` (the default tactic closes every goal) | Proved in this repository's build. |
| gz's `gzcore::zlib` writes a zlib stream (RFC 1950) that the reference `decode` reads back as the input. | same file | Proved in this repository's build. |
| `zip::decompress` (the zlib format, used by `--format zlib -d`) returns what the reference `decode` returns. | `vendor/rattle-zlib/zip/src/lib.rt` | Functional correctness against the specification. |
| The whole executable has no undefined behavior: no out-of-bounds access, no data race, no use after free, no invalid system call argument, relative to Rattle's formal model of x86-64 and Linux. This includes gz's own code. | the `verdict` step of the build | Memory safety. gz's own code may still *panic* (overflow or a bad index aborts the process) or loop forever; a panic is a crash, not a memory error. |

The specification is `vendor/rattle-zlib/format`: about 500 lines of ordinary Rattle that follow RFC 1950 and RFC 1951 slowly and plainly.
A contract in the proved crates calls it through its `twin` in AnTT (Rattle's proof language). A reader who wants to trust the claim
reads those 500 lines, `Claims.antt` and the two contracts above.

## What is not proved

- **The gzip container.** The header parser, the trailer check, multi-member handling, the CRC-32 (slice-by-16, four lanes, `combine`), and the choice of
  output buffer size are plain code (`src/gzip.rs`, `src/crc32.rs`, `src/engine.rs`). They are tested: `tests/run.sh` (180 checks against GNU gzip, python's
  zlib and corrupted files) and `tests/fuzz.py` (differential fuzzing against GNU gzip: thousands of mutated files, same verdict on each, no crashes).
  So "decompression proved correct" means: *the deflate stage is proved against the formal spec*; a bug in the CRC check could still accept a corrupt file.
- **The command line and file handling**: suffixes, overwrite checks, permissions, timestamps, `-r`, exit codes.
- **Threading**: the split of the input into independent blocks, their order in the output, the parallel CRC. Safe (no data race: it is in the verdict), not proved correct.
- **Termination and resource use.** A request can still run out of memory. gz holds the whole input and output in memory; `--max-output` bounds the output.
- **That the specification is RFC 1951.** Nobody can prove that. Anthropic's example tests the reference decoder against zlib; `tests/run.sh` also checks that
  gz's output decodes under python's zlib and that gz decodes python's output, byte for byte.
- **Compression ratio and speed.** The proof says the encoder's output is valid, not that it is small.

## What you have to trust

- **The Rattle compiler and logic**, a research preview that is, in its own words, "not security audited" and "should not be used for deployment or
  verification of untrusted or malicious code". Its source is Anthropic's. The binary gz is built with is an unofficial prebuilt one, checked against a second independent build:
  [TOOLCHAIN.md](TOOLCHAIN.md). A proof is only as good as the model it is about (the x86 and Linux models, the standard library's recorded proofs).
- **The `--max-output` limit is a guard, not a sandbox.** For untrusted archives, also run gz under an OS limit (`ulimit -v`, cgroups, a container).
- **The dialect's desugaring** (Rust-like `src/*.rs` into Rattle) is trusted and tested, not proved.

## Check it yourself

```sh
scripts/fetch-toolchain.sh && scripts/build.sh     # fails if any proof fails; about 6 minutes
cat bin/gz.build-log                               # the compiler's hash, the crates proved, the executable's hash
```

`scripts/build_crates.py` prints one line per compiler step (`bodies`, `interface`, `contracts`, `theorem`, `typing`) per crate and then `verdict` for the
program. A crate whose contract is not proved stops the build with the open goal. We checked that the check bites: changing `out.truncate(len)` to
`out.truncate(len / 2)` in `gzcore::deflate` (which cuts the compressed stream in half) makes the build stop at `gzcore theorem` with
`goal returns, line 22 : ⟦Deflates data.now result⟧`, and no executable is written.
`GZ_UNPROVED=1 scripts/build.sh` skips all of this and prints `UNPROVED`; its output has no verdict, and `bin/gz.build-log` is not written.

Release binaries are built by `.github/workflows/release.yml` with the proofs checked, and ship with their build log.
