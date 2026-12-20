# What `unpack` refuses, and why

`unpack` reads tar, tar.gz, tar.xz and zip archives and writes only what passes one policy, the same for every format
(`src/unpack/mod.rs`). An entry that fails is **refused**: nothing of it is written. An entry that is fine except for a
dangerous detail is **neutralised**: written without the detail. Both are listed in the `--json` report with a reason code.

The policy assumes the archive is hostile and the target directory is yours. It does not try to protect a target
directory that someone else can write to at the same time (races between extraction and another process are out of scope),
and it never runs anything it extracts.

## Names

| Reason code | Refused when | Example |
|---|---|---|
| `absolute-path` | the name starts with `/`, or with a drive letter such as `C:` | `/etc/cron.d/x`, `C:\Windows\x` |
| `path-traversal` | any component is `..` (even in the middle: `a/../b`) | `../../.ssh/authorized_keys` |
| `bad-name` | the name has a NUL or a control character | `ok\0../../x`, `evil\nname` |
| `non-utf8-name` | the name is not valid UTF-8 (extracting it could differ between systems) | |
| `name-too-long` | more than 4096 bytes in all, or 255 in one component | |
| `too-deep` | more than 128 components | |

Zip names are read with `\` as a separator too, because Windows tools write it. Leading `./` and empty components are dropped.
Names that come from pax records and GNU long-name records are checked exactly like names in the header.

## Collisions and tricks with earlier entries

| Reason code | Refused when |
|---|---|
| `duplicate` | a second entry has the name of an earlier one (directories may repeat) |
| `parent-not-directory` | a path goes through a regular file made earlier |
| `write-through-symlink` | a path goes through a symbolic link made earlier (this closes the "symlink, then file under it" attack) |
| `exists` | the target path already exists on disk (use `--overwrite` to replace; it never follows links) |

## Links

| Reason code | Refused when |
|---|---|
| `symlink-absolute` | the link target starts with `/` |
| `symlink-escape` | following the target, with every link the archive made so far, leaves the target directory (`../..`, or `x/up/..` where `x/up` is itself a link) |
| `symlink-loop` | following the target takes more than 40 link steps |
| `symlinks-disabled` | `--no-symlinks` was given |
| `hardlink-target` | a hard link does not name a regular file extracted earlier from the same archive (so never `/etc/passwd`, and never a symlink) |

Relative links that stay inside the target directory (`../lib/libx.so` from `bin/`) are kept: distribution archives need them.

## Special files and permissions

| Reason code | What happens |
|---|---|
| `special-file` | character and block devices, fifos and sockets are refused |
| `unsupported-type` | any entry type `unpack` does not know (tar sparse files, for example) is refused |
| `setuid-stripped`, `setgid-stripped`, `sticky-stripped` | **neutralised**: the file is extracted without the bit. Permission bits other than these are kept, with the owner always able to read and write the file (and enter the directory) |

`unpack` never changes ownership. Directory permissions and times are applied after the last entry, so a read-only directory
does not block the files inside it.

## Bombs and limits

| Reason code | Effect | Default | Option |
|---|---|---|---|
| `file-size-limit` | the entry is refused before any of its data is read | 16 GiB | `--max-file` |
| `total-size-limit` | the extraction stops (exit 1) | 16 GiB | `--max-total` |
| `too-many-entries` | the extraction stops | 1,000,000 | `--max-entries` |
| `ratio-limit` | the extraction stops (tar family), or the entry is refused before decoding (zip) | 1000:1, judged only after 64 MiB | `--max-ratio` |
| `overlapping-entries` | a zip whose entries share bytes of the file is refused whole (the technique of zip quines and overlapping-file bombs) | | |

The xz dictionary memory is limited by `--max-memory` (default 1 GiB). The compressed streams themselves are also
capped by the output limits: a `.tar.xz` cannot make `unpack` produce more than `--max-total` plus tar overhead.

## Zip specifics

| Reason code | Refused when |
|---|---|
| `encrypted` | the entry is encrypted |
| `unsupported-method` | the method is not stored (0) or deflate (8) |
| `local-header-mismatch` | the local header is missing, or names another file than the central directory |
| `size-mismatch` | the data decodes to a different size than declared (also: more data than a tar header says) |
| `crc-mismatch` | the CRC-32 differs from the central directory (the half-written file is removed) |

Sizes always come from the central directory; data descriptors are not needed. Zip64 is supported.

## Exit status and the report

`0` everything was extracted. `3` some entries were refused (the rest were extracted; use `--strict` to stop at the first).
`1` an error, a corrupt archive, or a limit that stopped the extraction. `2` usage error.

`unpack check ARCHIVE --json` reads and decodes everything, writes nothing, and prints the same report:
`status` is `ok`, `refused`, `aborted` or `error`, followed by counts, the limits in force, and one record per refused or neutralised entry
(`name`, `type`, `action`, `reason`, `detail`).

## What this does not cover

- Files written by other tools into the target directory while `unpack` runs.
- Case-insensitive file systems: `A` and `a` are different names to `unpack` and the same file to macOS and Windows.
- Text in names that looks like something else to a terminal or a shell (control characters are refused, other lookalikes are not).
- What you do with the extracted files afterwards.
- Bugs. `unpack` is memory-safe in Rattle's model (see [PROOF-UNPACK.md](PROOF-UNPACK.md)); its policy is tested, not proved.
