# Launch kit (drafts, nothing here has been posted)

Every number below is from `bench/RESULTS.md` (best of 5 or 2 runs, AMD EPYC Zen 3, 4 pinned cores, shared machine). Re-check them after any rebuild.

## Before posting

1. Create `babang1da/rattle-gz`, push, and let CI go green (`ci.yml` builds with every proof checked: about 6 minutes plus a 1.3 GB toolchain download on a cache miss).
2. Publish a release `v0.1.0`; `release.yml` builds the proved binary and attaches `gz-linux-x86_64`, its `.sha256` and its `.build-log`. Then run `install.sh` on a clean Linux box.
3. Put the description and topics below into the repository settings; upload `docs/img/social.png` (1280x640) as the social preview.
4. Replace the advisory link in `.github/ISSUE_TEMPLATE/config.yml` if the repository name differs; enable private vulnerability reporting.
5. Re-run `bench/` on a quiet machine if you can, and update the README and this file together.

## Suggested GitHub description (291 characters)

```
gzip/pigz-compatible CLI on Anthropic's formally verified deflate (Rattle). Decoder proved against a formal spec, 2.1x faster than GNU gzip, ties libdeflate. Compression 2.7x faster than gzip at -6, multithreaded, zlib/raw, --max-output vs gzip bombs. One 0.5 MB static binary, Linux x86-64.
```

## 20 topics

`gzip` `pigz` `gunzip` `deflate` `compression` `decompression` `zlib` `libdeflate` `formal-verification` `rattle` `rattle-lang` `cli` `command-line-tool`
`multithreading` `performance` `benchmark` `static-binary` `memory-safety` `linux` `gzip-bomb`

## X (post, with `docs/img/hero.png`)

```
gz: a gzip you can point at a spec.

Drop-in for gzip/pigz, built on Anthropic's formally verified deflate (Rattle's zlib example):
- decompress 2.1x faster than GNU gzip (1.8-2.4x on 5 corpora), ties libdeflate
- -6 compression 2.7x faster than gzip, 0.8% smaller
- -p N threads, zlib/raw, --max-output for gzip bombs
- one 0.5 MB static binary

Deflate is proved against a 500-line spec; the gzip framing is only tested. Details + honest benchmark (libdeflate wins 2 of 5 files):
github.com/babang1da/rattle-gz
```

Follow-up replies (one each): the speed chart (`docs/img/decompress.svg`), the compression speed-against-ratio plot, and `docs/PROOF.md` ("what proved does and does not mean").

## Show HN

**Title:** Show HN: gz, a gzip-compatible CLI on a formally verified deflate decoder (Rattle)

**Text:**

```
gz is a gzip/pigz replacement that runs the verified zlib example from Anthropic's Rattle research language
(https://github.com/anthropics/rattle, rattle/examples/zlib) behind a normal CLI: -d -c -k -f -t -l -r -S -1..-9, stdin/stdout,
multi-member files, CRC-32 and size checks, names and mtimes, refusing to overwrite without -f. It adds -p N (threads, like pigz),
zlib and raw deflate (--format), and --max-output to stop gzip bombs.

What is proved: the inflate and deflate stages against a ~500-line reference decoder that follows RFC 1951 (functional correctness, and no
panics or non-termination), and the whole executable against undefined behavior in Rattle's model of x86-64 Linux. What is not: the gzip
header, the CRC-32, threading and the CLI. Those are plain code, tested against GNU gzip (181 checks) and fuzzed differentially (no
disagreement on 1500 mutated files). docs/PROOF.md says exactly what the build checks and what you have to trust (an unofficial prebuilt
compiler, checked against a second independent build; Rattle itself is a research preview that is not security audited).

Numbers (Zen 3, 4 pinned cores, shared machine, best of 5; every number is reproducible from bench/):
- decompression, 5 corpora: 2.1x faster than GNU gzip (1.8-2.4x). Against libdeflate it is a tie on Silesia and the source tree, 20% faster on enwik8,
  and slower on a 26 MB JSON file (-19%) and a 7 MB log (-9%).
- compression -6, one thread: 2.7x faster than gzip with 0.8% smaller output, 1.3x faster than libdeflate -6 at the same size. At -1, libdeflate's output is 4.5% smaller.
- -p 4 vs pigz -p 4 at -6: 1.9x faster, 1% smaller.
Limits: Linux x86-64 only, whole input and output in memory (no streaming yet), -p>1 writes several gzip members.

The decoder and encoder are Anthropic's, vendored with their notices; I wrote the gzip layer, the CLI, a build driver that runs the compiler's
steps without Bazel, and the benchmark. Happy to hear where the benchmark is unfair.
```

## Reddit

Pick one subreddit per day; read each one's self-promotion rules first, and put the repository link in the body, not only in a comment.

**r/commandline** (and r/linux if the mods allow it): title `gz: a gzip/pigz-compatible CLI, 2x faster than gzip, built on a formally verified deflate decoder`

```
I built a drop-in gzip/pigz replacement around the verified zlib example from Anthropic's Rattle language. Same flags and files as gzip (-d -c -k -f -t -l -r -S -1..-9,
multi-member, CRC checks), plus -p N, zlib/raw formats, and --max-output to cap decompressed size for untrusted files. One static 0.5 MB binary, Linux x86-64.

Benchmarks on 5 corpora (Silesia, enwik8, source tree, JSON, nginx log): decompression 1.8-2.4x faster than GNU gzip, on par with libdeflate (faster on one file, slower on two);
level 6 compression 2.7x faster than gzip with slightly smaller output. Everything is reproducible from bench/ in the repo, and the README says what is *not* proved.

Repo: github.com/babang1da/rattle-gz
```

**r/programming** or **r/compsci** (angle: what a proof of a decompressor does and does not give you): title `What "formally verified decompressor" covers in practice: a gzip CLI built on Anthropic's proved deflate`

```
The deflate decoder in gz is proved equal to a 500-line reference spec; the CRC, the gzip header and the CLI around it are not. This repo is a worked example of drawing that line
honestly (docs/PROOF.md), with a build that fails when a proof fails, a mutation check that shows it fails, and a differential fuzzer against GNU gzip for the part that is only tested.
The speed numbers are on the same page: 2x GNU gzip, tie with libdeflate on whole files.
```

**r/rust**: not a Rust project (Rattle's Rust dialect is only the syntax of the CLI part); skip unless a mod welcomes it.

## Claims you can make, and the ones you cannot

| Can say | Cannot say |
|---|---|
| The deflate decoder gz runs is proved against a formal spec of RFC 1951 | gz is "formally verified" or "bug free" (the gzip layer is not) |
| The executable is proved free of undefined behavior (Rattle's model) | gz is secure against malicious files (Rattle is not security audited; `--max-output` is a guard, not a sandbox) |
| 2.1x faster than GNU gzip at decompression (5 corpora, Zen 3) | faster than libdeflate (a tie, slower on 2 of 5 files) or "1.5x libdeflate" (not reproduced on Zen 3) |
| 2.7x faster than gzip -6 with smaller output; 1.9x faster than pigz -p 4 | better ratio than libdeflate at every level (it wins at -1) |
| Drop-in for the common gzip flags | a full gzip clone (see Limits in the README) |
