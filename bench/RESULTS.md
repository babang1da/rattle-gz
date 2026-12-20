# Benchmark results

Measured 2026-12-20 17:38:37 UTC on **AMD EPYC Processor (with IBPB)**, kernel 6.12.113+deb13-cloud-amd64, with every command pinned to CPUs `0-3` of 8 (so at most 4 threads). The machine was shared with other jobs: load average 13.4 at the start, 10.1 at the end. Each number is the best of 5 runs (decompression) or 2 runs (compression).
Tools: gzip 1.13; pigz 2.8; libdeflate-gzip 1.27; `gz 0.1.0`. Reproduce: see [bench/README.md](README.md).

MB/s is uncompressed bytes per second of wall-clock time. CPU is user+sys seconds. RSS is the peak resident memory of the process.

## Decompression

All decompressors read the same file per corpus: `gzip -6 -n` of the corpus. Output goes to `/dev/null`. The single-thread rows are 1 core of work (pigz still runs a reader and a checker thread beside its inflate thread: its CPU can exceed its wall time).

### Single-thread

| corpus | tool | wall s | MB/s | CPU s | peak RSS MB | vs gzip |
|---|---|---:|---:|---:|---:|---:|
| Silesia (tar, 212 MB) | gzip 1.13 | 1.433 | 148 | 1.427 | 11 | 1.00x |
| Silesia (tar, 212 MB) | pigz -p 1 | 0.908 | 233 | 0.896 | 11 | 1.58x |
| Silesia (tar, 212 MB) | libdeflate gzip | 0.638 | 332 | 0.632 | 268 | 2.25x |
| Silesia (tar, 212 MB) | gz -p 1 | 0.642 | 330 | 0.637 | 268 | 2.23x |
| enwik8 (100 MB) | gzip 1.13 | 0.795 | 126 | 0.774 | 11 | 1.00x |
| enwik8 (100 MB) | pigz -p 1 | 0.573 | 175 | 0.555 | 11 | 1.39x |
| enwik8 (100 MB) | libdeflate gzip | 0.402 | 249 | 0.379 | 131 | 1.98x |
| enwik8 (100 MB) | gz -p 1 | 0.335 | 299 | 0.318 | 131 | 2.37x |
| source code (tar, 59 MB) | gzip 1.13 | 0.339 | 174 | 0.326 | 12 | 1.00x |
| source code (tar, 59 MB) | pigz -p 1 | 0.213 | 276 | 0.211 | 12 | 1.59x |
| source code (tar, 59 MB) | libdeflate gzip | 0.166 | 354 | 0.152 | 70 | 2.04x |
| source code (tar, 59 MB) | gz -p 1 | 0.168 | 349 | 0.147 | 69 | 2.01x |
| JSON (26 MB) | gzip 1.13 | 0.133 | 196 | 0.130 | 12 | 1.00x |
| JSON (26 MB) | pigz -p 1 | 0.072 | 365 | 0.069 | 12 | 1.86x |
| JSON (26 MB) | libdeflate gzip | 0.053 | 493 | 0.050 | 30 | 2.51x |
| JSON (26 MB) | gz -p 1 | 0.066 | 399 | 0.060 | 29 | 2.03x |
| nginx log (7 MB) | gzip 1.13 | 0.030 | 236 | 0.028 | 12 | 1.00x |
| nginx log (7 MB) | pigz -p 1 | 0.014 | 490 | 0.013 | 12 | 2.07x |
| nginx log (7 MB) | libdeflate gzip | 0.015 | 455 | 0.014 | 12 | 1.93x |
| nginx log (7 MB) | gz -p 1 | 0.017 | 416 | 0.015 | 12 | 1.76x |

### Multi-thread (4 threads)

| corpus | tool | wall s | MB/s | CPU s | peak RSS MB | vs gzip |
|---|---|---:|---:|---:|---:|---:|
| Silesia (tar, 212 MB) | pigz -p 4 | 2.945 | 72 | 1.833 | 11 | 0.49x |
| Silesia (tar, 212 MB) | gz -p 4 | 0.609 | 348 | 0.666 | 268 | 2.35x |
| enwik8 (100 MB) | pigz -p 4 | 1.433 | 70 | 0.851 | 11 | 0.56x |
| enwik8 (100 MB) | gz -p 4 | 0.341 | 293 | 0.346 | 131 | 2.33x |
| source code (tar, 59 MB) | pigz -p 4 | 0.641 | 92 | 0.372 | 12 | 0.53x |
| source code (tar, 59 MB) | gz -p 4 | 0.158 | 372 | 0.160 | 69 | 2.14x |
| JSON (26 MB) | pigz -p 4 | 0.123 | 213 | 0.099 | 12 | 1.08x |
| JSON (26 MB) | gz -p 4 | 0.063 | 415 | 0.059 | 29 | 2.12x |
| nginx log (7 MB) | pigz -p 4 | 0.045 | 157 | 0.028 | 12 | 0.66x |
| nginx log (7 MB) | gz -p 4 | 0.020 | 354 | 0.018 | 12 | 1.50x |

## Compression

Single-thread rows: one core of work per tool (pigz `-p 1`, gz `-p 1`: one deflate stream in one member). Multi-thread rows: pigz `-p 4` (128 KiB blocks, pigz default) and gz `-p 4` (independent 4 MiB blocks written as gzip members). Every output was decompressed by libdeflate's gzip and compared with the original.

Ratio is original size divided by compressed size (higher is better). `libdeflate -12` is its slowest level, shown once as a ceiling.

### Silesia (tar, 212 MB), single-thread

| level | gzip 1.13 ratio | gzip 1.13 MB/s | pigz -p 1 ratio | pigz -p 1 MB/s | libdeflate gzip ratio | libdeflate gzip MB/s | gz -p 1 ratio | gz -p 1 MB/s |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 2.739 | 51.8 | 2.743 | 63.7 | 2.884 | 92.4 | 2.729 | 168.4 |
| 2 | 2.822 | 47.1 | 2.825 | 56.3 | 2.982 | 65.1 | 2.802 | 130.8 |
| 3 | 2.901 | 31.3 | 2.904 | 40.7 | 3.021 | 61.3 | 2.964 | 90.5 |
| 4 | 2.983 | 35.1 | 2.984 | 36.4 | 3.051 | 62.4 | 3.064 | 76.4 |
| 5 | 3.065 | 25.3 | 3.064 | 28.7 | 3.109 | 61.4 | 3.090 | 67.3 |
| 6 | 3.106 | 18.8 | 3.106 | 19.2 | 3.140 | 50.9 | 3.174 | 67.6 |
| 7 | 3.120 | 15.8 | 3.119 | 16.3 | 3.157 | 42.9 | 3.193 | 64.8 |
| 8 | 3.131 | 10.9 | 3.130 | 10.5 | 3.175 | 28.0 | 3.234 | 40.2 |
| 9 | 3.133 | 8.9 | 3.132 | 8.5 | 3.177 | 24.1 | 3.254 | 33.1 |
| 12 |  |  |  |  | 3.277 | 5.1 |  |  |

### Silesia (tar, 212 MB), multi-thread (4)

| level | pigz -p 4 ratio | pigz -p 4 MB/s | gz -p 4 ratio | gz -p 4 MB/s |
|---|---:|---:|---:|---:|
| 1 | 2.746 | 137.2 | 2.728 | 279.0 |
| 2 | 2.830 | 89.5 | 2.800 | 149.1 |
| 3 | 2.911 | 69.9 | 2.962 | 184.7 |
| 4 | 2.984 | 63.1 | 3.063 | 113.9 |
| 5 | 3.064 | 63.8 | 3.088 | 165.4 |
| 6 | 3.106 | 64.4 | 3.172 | 119.5 |
| 7 | 3.119 | 53.2 | 3.191 | 167.3 |
| 8 | 3.130 | 28.8 | 3.232 | 100.6 |
| 9 | 3.132 | 26.1 | 3.252 | 98.8 |

### enwik8 (100 MB), single-thread

| level | gzip 1.13 ratio | gzip 1.13 MB/s | pigz -p 1 ratio | pigz -p 1 MB/s | libdeflate gzip ratio | libdeflate gzip MB/s | gz -p 1 ratio | gz -p 1 MB/s |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 2.366 | 38.8 | 2.364 | 54.0 | 2.555 | 92.5 | 2.441 | 130.8 |
| 2 | 2.456 | 40.6 | 2.453 | 47.9 | 2.617 | 68.5 | 2.471 | 112.7 |
| 3 | 2.531 | 32.3 | 2.528 | 33.8 | 2.648 | 54.1 | 2.600 | 95.1 |
| 4 | 2.635 | 31.1 | 2.631 | 34.1 | 2.659 | 60.4 | 2.692 | 76.4 |
| 5 | 2.714 | 18.0 | 2.711 | 20.9 | 2.719 | 43.6 | 2.700 | 71.0 |
| 6 | 2.738 | 14.1 | 2.735 | 14.7 | 2.733 | 42.8 | 2.755 | 60.3 |
| 7 | 2.742 | 13.7 | 2.739 | 13.3 | 2.739 | 35.2 | 2.761 | 48.7 |
| 8 | 2.744 | 12.5 | 2.740 | 12.4 | 2.759 | 29.8 | 2.826 | 37.3 |
| 9 | 2.744 | 12.7 | 2.741 | 12.4 | 2.759 | 19.7 | 2.832 | 24.8 |
| 12 |  |  |  |  | 2.849 | 6.5 |  |  |

### enwik8 (100 MB), multi-thread (4)

| level | pigz -p 4 ratio | pigz -p 4 MB/s | gz -p 4 ratio | gz -p 4 MB/s |
|---|---:|---:|---:|---:|
| 1 | 2.367 | 126.6 | 2.440 | 219.2 |
| 2 | 2.457 | 115.5 | 2.469 | 280.0 |
| 3 | 2.534 | 99.5 | 2.599 | 186.9 |
| 4 | 2.631 | 111.4 | 2.690 | 144.2 |
| 5 | 2.711 | 54.9 | 2.698 | 140.1 |
| 6 | 2.735 | 60.1 | 2.753 | 127.5 |
| 7 | 2.739 | 31.4 | 2.759 | 79.7 |
| 8 | 2.740 | 41.1 | 2.824 | 107.6 |
| 9 | 2.741 | 22.8 | 2.830 | 53.7 |

### source code (tar, 59 MB), single-thread

| level | gzip 1.13 ratio | gzip 1.13 MB/s | pigz -p 1 ratio | pigz -p 1 MB/s | libdeflate gzip ratio | libdeflate gzip MB/s | gz -p 1 ratio | gz -p 1 MB/s |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 3.681 | 65.2 | 3.679 | 88.0 | 4.060 | 125.2 | 3.804 | 171.5 |
| 2 | 3.871 | 61.4 | 3.869 | 72.3 | 4.212 | 97.0 | 3.835 | 167.6 |
| 3 | 4.008 | 53.0 | 4.005 | 62.1 | 4.329 | 71.4 | 4.136 | 109.6 |
| 4 | 4.320 | 42.3 | 4.318 | 55.0 | 4.396 | 76.8 | 4.425 | 92.0 |
| 5 | 4.480 | 32.7 | 4.478 | 35.6 | 4.476 | 59.3 | 4.485 | 67.8 |
| 6 | 4.555 | 23.7 | 4.554 | 27.4 | 4.530 | 57.8 | 4.573 | 79.7 |
| 7 | 4.565 | 24.7 | 4.564 | 24.9 | 4.562 | 48.8 | 4.614 | 61.8 |
| 8 | 4.581 | 17.8 | 4.579 | 18.7 | 4.586 | 39.1 | 4.707 | 50.3 |
| 9 | 4.585 | 13.8 | 4.583 | 13.6 | 4.591 | 35.7 | 4.720 | 38.3 |
| 12 |  |  |  |  | 4.758 | 4.7 |  |  |

### source code (tar, 59 MB), multi-thread (4)

| level | pigz -p 4 ratio | pigz -p 4 MB/s | gz -p 4 ratio | gz -p 4 MB/s |
|---|---:|---:|---:|---:|
| 1 | 3.688 | 136.7 | 3.801 | 177.1 |
| 2 | 3.884 | 178.5 | 3.833 | 276.6 |
| 3 | 4.025 | 109.7 | 4.133 | 134.3 |
| 4 | 4.318 | 97.9 | 4.420 | 133.4 |
| 5 | 4.478 | 84.3 | 4.479 | 146.7 |
| 6 | 4.554 | 100.1 | 4.566 | 159.5 |
| 7 | 4.564 | 68.7 | 4.607 | 125.1 |
| 8 | 4.579 | 41.6 | 4.700 | 78.6 |
| 9 | 4.583 | 22.8 | 4.715 | 58.0 |

### JSON (26 MB), single-thread

| level | gzip 1.13 ratio | gzip 1.13 MB/s | pigz -p 1 ratio | pigz -p 1 MB/s | libdeflate gzip ratio | libdeflate gzip MB/s | gz -p 1 ratio | gz -p 1 MB/s |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 5.541 | 85.0 | 5.535 | 110.5 | 5.908 | 175.5 | 5.919 | 265.2 |
| 2 | 5.820 | 83.6 | 5.813 | 109.9 | 6.179 | 105.5 | 5.950 | 228.7 |
| 3 | 5.996 | 84.8 | 5.990 | 111.1 | 6.395 | 118.4 | 6.298 | 185.5 |
| 4 | 6.349 | 65.8 | 6.360 | 80.7 | 6.542 | 114.5 | 6.642 | 112.9 |
| 5 | 6.612 | 56.0 | 6.623 | 66.7 | 6.680 | 95.0 | 6.759 | 106.3 |
| 6 | 6.785 | 43.6 | 6.796 | 47.3 | 6.823 | 55.9 | 6.886 | 76.4 |
| 7 | 6.821 | 38.2 | 6.832 | 41.0 | 6.863 | 64.4 | 6.928 | 81.8 |
| 8 | 6.847 | 29.5 | 6.859 | 30.5 | 6.904 | 64.8 | 7.008 | 61.8 |
| 9 | 6.847 | 31.3 | 6.859 | 31.0 | 6.904 | 61.1 | 7.030 | 46.7 |
| 12 |  |  |  |  | 7.115 | 6.5 |  |  |

### JSON (26 MB), multi-thread (4)

| level | pigz -p 4 ratio | pigz -p 4 MB/s | gz -p 4 ratio | gz -p 4 MB/s |
|---|---:|---:|---:|---:|
| 1 | 5.552 | 185.1 | 5.912 | 290.1 |
| 2 | 5.842 | 157.2 | 5.941 | 281.7 |
| 3 | 6.026 | 200.3 | 6.290 | 247.1 |
| 4 | 6.360 | 190.6 | 6.633 | 207.0 |
| 5 | 6.623 | 158.3 | 6.749 | 230.9 |
| 6 | 6.796 | 45.1 | 6.876 | 168.8 |
| 7 | 6.832 | 119.3 | 6.918 | 163.7 |
| 8 | 6.859 | 83.6 | 6.998 | 143.8 |
| 9 | 6.859 | 100.9 | 7.019 | 111.6 |

### nginx log (7 MB), single-thread

| level | gzip 1.13 ratio | gzip 1.13 MB/s | pigz -p 1 ratio | pigz -p 1 MB/s | libdeflate gzip ratio | libdeflate gzip MB/s | gz -p 1 ratio | gz -p 1 MB/s |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 12.014 | 133.6 | 11.960 | 221.0 | 13.795 | 198.3 | 12.926 | 117.6 |
| 2 | 12.461 | 139.5 | 12.394 | 214.5 | 13.702 | 144.3 | 12.923 | 266.0 |
| 3 | 13.195 | 120.2 | 13.126 | 211.6 | 14.237 | 163.8 | 13.560 | 249.0 |
| 4 | 14.399 | 102.2 | 14.340 | 119.2 | 15.144 | 129.6 | 17.334 | 126.0 |
| 5 | 15.663 | 93.7 | 15.586 | 100.2 | 15.382 | 129.3 | 18.717 | 118.2 |
| 6 | 17.364 | 66.7 | 17.265 | 76.3 | 18.220 | 105.5 | 17.294 | 105.2 |
| 7 | 17.637 | 60.1 | 17.537 | 66.8 | 19.435 | 66.3 | 18.765 | 79.6 |
| 8 | 19.573 | 28.4 | 19.458 | 30.2 | 20.075 | 48.8 | 18.830 | 64.8 |
| 9 | 19.590 | 24.5 | 19.476 | 23.4 | 20.197 | 40.9 | 20.113 | 51.6 |
| 12 |  |  |  |  | 21.152 | 4.3 |  |  |

### nginx log (7 MB), multi-thread (4)

| level | pigz -p 4 ratio | pigz -p 4 MB/s | gz -p 4 ratio | gz -p 4 MB/s |
|---|---:|---:|---:|---:|
| 1 | 12.013 | 70.6 | 12.916 | 334.4 |
| 2 | 12.463 | 305.8 | 12.913 | 283.0 |
| 3 | 13.232 | 250.9 | 13.554 | 255.1 |
| 4 | 14.340 | 228.8 | 17.323 | 177.5 |
| 5 | 15.586 | 239.1 | 18.700 | 165.9 |
| 6 | 17.265 | 127.3 | 17.280 | 148.4 |
| 7 | 17.537 | 135.6 | 18.743 | 125.2 |
| 8 | 19.458 | 74.6 | 18.812 | 79.7 |
| 9 | 19.476 | 66.5 | 20.091 | 75.6 |

### Peak memory when compressing (MB, level 6)

| corpus | gzip 1.13 | pigz -p 1 | libdeflate gzip | gz -p 1 | pigz -p 4 | gz -p 4 |
|---|---:|---:|---:|---:|---:|---:|
| Silesia (tar, 212 MB) | 11 | 11 | 268 | 331 | 11 | 333 |
| enwik8 (100 MB) | 11 | 11 | 132 | 166 | 11 | 182 |
| source code (tar, 59 MB) | 12 | 12 | 70 | 82 | 12 | 96 |
| JSON (26 MB) | 12 | 12 | 30 | 34 | 12 | 39 |
| nginx log (7 MB) | 12 | 12 | 12 | 12 | 12 | 12 |

Failed checks: 0

