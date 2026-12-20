# Reproducing the benchmark

Every number in the README comes from `bench/results.json`, which `bench/run.py` writes. To get your own:

```sh
bench/fetch-corpora.sh /tmp/gz-data          # Silesia, enwik8, Rattle sources, GitHub JSON, nginx log; SHA-256 pinned; ~700 MB
bench/build-refs.sh /tmp/gz-refs             # libdeflate 1.27 and pigz 2.8 from source (needs a C compiler; GNU gzip is the system one)
scripts/build.sh                             # bin/gz, with the proofs checked
bench/run.py --data /tmp/gz-data --refs /tmp/gz-refs --gz bin/gz --work /tmp/gz-work --out bench/results.json
bench/report.py bench/results.json           # bench/RESULTS.md and docs/img/*.svg
```

`bench/run.py --quick` runs levels 1, 6 and 9 once and takes a few minutes. The full run takes about half an hour.

`bench/results.json` in this repository was measured with the proved `gz` whose executable SHA-256 is
`7c227daffe39d9d4518d3e66d8df24020de2a820a5589020440b276a08e645ec` (source commit `9fb5f82`). The later commits change only the `--help`
first line and add the `(totals)` line of `-l`; decompressing Silesia took the same CPU time (0.67 s against 0.68 s, best of 7).

## Method

- **Pinned CPUs.** Each command runs with CPU affinity limited to `--cpus` (default `0-3`), so a "4-thread" row never uses more than four cores,
  and a single-thread row is one core of work. Run it on a quiet machine: the harness records the load average at the start and the end.
- **What is timed.** Wall-clock around the child process (`perf_counter`), user+sys CPU and peak RSS from `wait4`. Input is a file argument
  with a warm page cache. Decompression writes to `/dev/null`; compression writes to a file in `--work`.
- **Best of N.** A table cell is the minimum over `--reps-dec` (5) or `--reps-comp` (2) runs; `results.json` also has the median wall time.
  The minimum is the least affected by other jobs on a shared machine.
- **One input for all decompressors.** The compressed file is `gzip -6 -n` of the corpus (GNU gzip is what produces most `.gz` files).
  Each tool's output is hashed once, outside the timing, and compared with the original.
- **Compression is verified too.** Every compressed output is decompressed with libdeflate's gzip (not with gz) and compared, outside the timing.
- **Fair settings.** gz and pigz are compared at the same `-p`; pigz's default block is 128 KiB with a shared dictionary, gz's is 4 MiB independent
  members (`-b`). libdeflate's gzip is single-threaded. Levels are the tools' own `-1` to `-9`; `libdeflate -12` is added as a ceiling.
- **What is not measured.** Streaming from a pipe, huge files (gz holds the input and the output in memory), small-file startup beyond what the
  nginx log shows, other CPUs. The verified decoder was tuned by its authors on one Zen 5 machine; results on other CPUs differ.

## Corpora

| File | Source | Bytes |
|---|---|---:|
| `silesia.tar` | Silesia corpus, `sun.aei.polsl.pl/~sdeor/corpus/silesia.zip`, sorted tar of its 12 files | 211,957,760 |
| `enwik8` | `mattmahoney.net/dc/enwik8.zip` | 100,000,000 |
| `rattle-src.tar` | `library/`, `logic/`, `examples/` of anthropics/rattle at commit 3237c1496 (source code) | 58,798,080 |
| `github-events.json` | `json-iterator/test-data` `large-file.json` (GitHub event JSON) | 26,141,343 |
| `nginx.log` | `elastic/examples` `nginx_logs` (access log) | 6,991,577 |

# The `unpack` benchmarks (xz decoding, extraction, hostile archives)

```sh
bench/fetch-xz-corpora.sh /tmp/xz-data       # Linux 6.12.123 tarball, Silesia (xz -6 made here), 7-Zip 25.01 static binary, the official xz test files; SHA-256 pinned
scripts/build-unpack.sh                      # bin/unpack, with the proofs checked
bench/xz_bench.py /tmp/xz-data bin/unpack --runs 5 --out bench/xz-results.json   # about 25 minutes; compression rows are one run
bench/xz_report.py                           # bench/XZ-RESULTS.md, the tables that the README quotes
tests/unpack.sh                              # round trips, the 80 official files, the hostile archives, fuzzing
python3 tests/make_evil.py /tmp/evil && python3 tests/unpack_evil.py bin/unpack /tmp/evil /tmp/evil-work --table docs/evil-table.md --tar
bench/make_unpack_hero.py bin/unpack /tmp/evil   # docs/img/unpack-hero.png and unpack-social.png (needs chromium)
```

- **Threads.** xz 5.8 decodes with all cores by default, so the table gives both `-T1` and `-T4` rows for each tool (`xz -T1/-T4`, `7zz -mmt1/-mmt4`, `unpack xz -T1/-T4`).
  A file written by one thread has a single block and cannot be decoded in parallel by anything.
- **What is timed.** Wall-clock around the child, output to `/dev/null`, peak RSS from `wait4`; best of `--runs`. Every tool's output is hashed outside the timing and compared.
- **The machine is shared.** The harness records the load average at the start. Other jobs ran on the same 8 CPUs during the measurement, so
  absolute times are pessimistic and noisy; ratios between tools run back to back are more reliable than any single number. Re-run on a quiet machine before quoting.
- **Extraction** unpacks the kernel tarball into a fresh directory with `unpack` and with GNU tar (which runs `xz` as a child process; `XZ_DEFAULTS=--threads=N` sets its threads) and compares the trees with `diff -r`.
  `bsdtar` was not available on the test machine (no C compiler to build libarchive, no root to install it), so it is not in the table.
- **The official xz test files** are fetched by `fetch-xz-corpora.sh` or by `tests/unpack.sh` as data; nothing from them is ever executed.
