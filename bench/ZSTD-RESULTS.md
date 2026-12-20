# Zstandard decoder benchmark

Measured 2026-12-20 20:40:45 UTC on **AMD EPYC Processor (with IBPB)**, kernel 6.12.113+deb13-cloud-amd64, both decoders pinned to CPUs `0,1` (one thread each), load average 5.8 at the start and 3.5 at the end (shared machine). Best of 5 runs.
Tools: *** Zstandard CLI (64-bit) v1.5.7, by Yann Collet ***; `unpack` unpack 0.1.0. Both write to `/dev/null`; every output was checked against the SHA-256 of the corpus. MB/s is uncompressed bytes per second of wall-clock time.

| corpus | zstd setting | compressed MB | zstd -d MB/s | unpack MB/s | unpack / zstd (time) | RSS MB zstd | RSS MB unpack | identical |
|---|---|---:|---:|---:|---:|---:|---:|:--:|
| Silesia (tar, 212 MB) | `-1` | 73.3 | 574 | 389 | 1.48x | 18 | 18 | yes |
| Silesia (tar, 212 MB) | `-3` | 66.2 | 546 | 324 | 1.69x | 18 | 18 | yes |
| Silesia (tar, 212 MB) | `-9` | 59.2 | 406 | 303 | 1.34x | 18 | 18 | yes |
| Silesia (tar, 212 MB) | `-19` | 52.8 | 290 | 230 | 1.26x | 18 | 18 | yes |
| Silesia (tar, 212 MB) | `-3 --long=27` | 65.7 | 376 | 269 | 1.40x | 133 | 194 | yes |
| Silesia (tar, 212 MB) | `--ultra -22 --long=27` | 52.3 | 294 | 173 | 1.70x | 133 | 194 | yes |
| enwik8 (100 MB) | `-1` | 40.7 | 584 | 321 | 1.82x | 18 | 18 | yes |
| enwik8 (100 MB) | `-3` | 35.4 | 451 | 285 | 1.58x | 18 | 18 | yes |
| enwik8 (100 MB) | `-9` | 31.1 | 336 | 218 | 1.54x | 18 | 18 | yes |
| enwik8 (100 MB) | `-19` | 26.9 | 161 | 140 | 1.15x | 18 | 18 | yes |
| enwik8 (100 MB) | `-3 --long=27` | 35.5 | 344 | 233 | 1.47x | 100 | 97 | yes |
| Linux 6.12 source (tar, first 300 MiB) | `-1` | 61.2 | 748 | 459 | 1.63x | 18 | 18 | yes |
| Linux 6.12 source (tar, first 300 MiB) | `-3` | 54.4 | 534 | 457 | 1.17x | 18 | 18 | yes |
| Linux 6.12 source (tar, first 300 MiB) | `-9` | 45.6 | 699 | 428 | 1.63x | 18 | 18 | yes |
| Linux 6.12 source (tar, first 300 MiB) | `-19` | 39.4 | 457 | 366 | 1.25x | 18 | 18 | yes |
| Linux 6.12 source (tar, first 300 MiB) | `-3 --long=27` | 53.2 | 468 | 340 | 1.38x | 133 | 193 | yes |

Geometric mean of unpack's time relative to zstd -d: **1.45x** (worst 1.82x, best 1.15x) over 16 files.
