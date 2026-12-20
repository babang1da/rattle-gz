# Launch kit for the Zstandard decoder (drafts, nothing here has been posted)

Every number is from `bench/ZSTD-RESULTS.md` (best of 5 runs, one thread each, shared machine; re-run `bench/zstd_bench.py` before posting). This kit belongs to the
`unpack` toolkit: post it after (or together with) the `unpack` launch in `docs/LAUNCH.md`, which has the pre-flight checklist (repository, CI, release `v0.1.0`, social preview).
Images: `docs/img/zstd-hero.png` (1280x820), `docs/img/zstd-social.png` (1280x640).

## Suggested GitHub description addition (use if the repository is described by this feature; 331 characters)

```
Memory-safe Zstandard decoder in Rattle: zstd -d and safe .tar.zst extraction, no C. Byte-identical to libzstd 1.5.7 on Silesia, enwik8 and Linux source at levels 1-22, --long and dictionaries; 1.45x the time of C zstd -d. Window and output limits for untrusted files. Linux x86-64 static binary.
```

## 20 topics

`zstd` `zstandard` `decompression` `unzstd` `tar-zst` `archive` `extraction` `memory-safety` `formal-verification` `rattle` `rattle-lang` `cve-2024-11477`
`7zip` `security` `cli` `command-line-tool` `static-binary` `benchmark` `linux` `decompression-bomb`

## X (post, with `docs/img/zstd-hero.png`)

```
A zstd -d with no C in it.

unpack zstd -d decodes Zstandard (RFC 8878) in Anthropic's Rattle, built so the compiler checks the whole binary for undefined behavior. 7-Zip's zstd decoder had an RCE in 2024 (CVE-2024-11477).

- byte-identical to libzstd 1.5.7: Silesia, enwik8, Linux src, levels 1-22, --long, dictionaries
- 1.45x the time of the C zstd -d (single thread), worst case 1.82x
- .tar.zst extraction that refuses ../ and symlink escapes; window/output limits

Proved: memory safety in Rattle's model. NOT proved: that it matches the RFC (it is tested + fuzzed vs libzstd).
github.com/babang1da/rattle-gz
```

## Show HN

**Title:** Show HN: A memory-safe Zstandard decoder (zstd -d, .tar.zst) written in Rattle

**Text:**

```
unpack is a small toolkit for safely unpacking archives (tar, zip, xz, gz) written in Anthropic's Rattle research language; this adds Zstandard.

`unpack zstd -d` is a zstd-compatible decompressor (-d -c -k -f -t -l, -D dictionaries, --long, --memory, --max-output), `unpack x.tar.zst -C dir` extracts with a policy that refuses path
traversal, symlink escapes and bombs, and `gz --format zstd -d` has the same decoder. The decoder is written from RFC 8878 (not a port).

What I can and cannot claim:
- The build runs Rattle's proof checker over the whole executable: no out-of-bounds access, use after free or data race in Rattle's model. It does not prove the decoder matches the RFC; that is tested:
  byte-identical to libzstd 1.5.7 on Silesia, enwik8 and 300 MiB of Linux source at levels 1-19, --long and --ultra -22, the zstd project's golden files, dictionaries, and 90,000 differential fuzz cases with no crash and no disagreement
  except two documented places where we are stricter.
- Speed: 1.45x the time of the C zstd -d on average, 1.82x worst case, one thread. It is not faster than libzstd and does not try to be.
- Rattle is a research preview ("not security audited"); I used an unofficial prebuilt compiler that I checked against a second independent build.
- Decoder only; no compression. Linux x86-64 only.

Repo, numbers and the reproduction scripts: https://github.com/babang1da/rattle-gz (docs/ZSTD.md)
```

## Reddit

**r/linux or r/programming title:** I wrote a zstd decoder in a language whose compiler proves memory safety; it is 1.45x the time of libzstd

**Body:** a shortened version of the Show HN text, with the hero image; lead with the limits (decoder only, tested not proved against the RFC, Linux x86-64) before the numbers.

**r/rust** (only if the Rattle angle is of interest there; the code is Rust-syntax): same text; say that Rattle compiles unchanged Rust only partly and that this decoder is original code, not a port of ruzstd.
