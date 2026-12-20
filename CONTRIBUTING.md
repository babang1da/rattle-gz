# Contributing

Small, focused pull requests are welcome. Three things have to stay true: `gz` stays a drop-in for the gzip options it lists, the
deflate engines stay the verified ones from Anthropic's example (`vendor/rattle-zlib` is not edited here; improvements to it belong
upstream), and every number in the README can be reproduced from `bench/`.

## Build and test

```sh
scripts/fetch-toolchain.sh          # once: about 1.3 GB, verifies two independent builds of the Rattle compiler
GZ_UNPROVED=1 scripts/build.sh      # bin/gz in a minute (drop the variable to also check every proof)
tests/run.sh                        # must print "failed 0"; compares with GNU gzip and python's zlib
python3 tests/fuzz.py bin/gz 1000   # differential fuzz against GNU gzip
```

See [docs/TOOLCHAIN.md](docs/TOOLCHAIN.md) for why the compiler is an unofficial prebuilt one, and [docs/PROOF.md](docs/PROOF.md) for what the
proofs cover. A change to the gzip framing, the CRC-32 or the command line is not covered by a proof, so it needs a test in `tests/run.sh`.

## Guidelines

- Source is Rattle's Rust dialect in `src/` plus one plain-Rattle crate in `crates/gzcore`; no dependencies beyond the standard library.
- Do not use FFI: it drops proofs from the build.
- A new option needs a case in `tests/run.sh` and a line in the `--help` text and the README.
- A performance claim needs a row in `bench/` that reproduces it.
- English only for code, messages and docs.

Bugs and feature requests: use the issue templates.

## unpack (xz, tar, zip)

`unpack` is built by `scripts/build-unpack.sh` and tested by `tests/unpack.sh` (round trips against `xz`, the official xz test files, hostile archives, fuzzing).
A change to the extraction policy needs a case in `tests/make_evil.py` (with the reason code it should produce) and a line in `docs/POLICY.md`; a change to a decoder needs
`tests/xz_official.sh` and the fuzzer to stay clean. `unpack` has its own DEFLATE decoder (`src/inflate/`): the verified one belongs to `gz`. Do not claim in the README more than `docs/PROOF-UNPACK.md` says.
