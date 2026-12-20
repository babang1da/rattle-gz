| Archive | Attack | What `unpack` reported | Result | GNU tar 1.35 `tar -xf` on the same file |
|---|---|---|---|---|
| ordinary tar with a relative symlink and a hard link | none (control) | `-` (extracted) | pass | no escape |
| ordinary zip with a relative symlink | none (control) | `-` (extracted) | pass | n/a |
| relative symlink with .. that stays inside | none (control) | `-` (extracted) | pass | no escape |
| tar entry ../evil.txt | path traversal (zip slip) | `path-traversal` (refused, rest extracted) | pass | no escape (exit 2, refused something) |
| a/b/../../../evil.txt | path traversal in the middle of a name | `path-traversal` (refused, rest extracted) | pass | no escape (exit 2, refused something) |
| zip entry ../../evil.txt | path traversal (zip slip) | `path-traversal` (refused, rest extracted) | pass | n/a |
| zip entry ..\..\evil.txt (Windows separators) | path traversal | `path-traversal` (refused, rest extracted) | pass | n/a |
| zip entry with a drive letter | absolute path | `absolute-path` (refused, rest extracted) | pass | n/a |
| tar entry /tmp/unpack-evil-absolute.txt | absolute path | `absolute-path` (refused, rest extracted) | pass | no escape |
| zip entry /tmp/unpack-evil-absolute2.txt | absolute path | `absolute-path` (refused, rest extracted) | pass | n/a |
| pax header path=../pax-evil.txt | path traversal hidden in a pax record | `path-traversal` (refused, rest extracted) | pass | no escape (exit 2, refused something) |
| GNU long name starting with ../ | path traversal in a ././@LongLink record | `path-traversal` (refused, rest extracted) | pass | no escape (exit 2, refused something) |
| name with an embedded NUL | parser differential | `bad-name` (refused, rest extracted) | pass | n/a |
| name with a newline | log and terminal injection | `bad-name` (refused, rest extracted) | pass | no escape |
| symlink to /etc | symlink to an absolute path | `symlink-absolute` (refused, rest extracted) | pass | extracted a symlink that points outside: out/etc -> /etc |
| symlink to ../.. | symlink out of the tree | `symlink-escape` (refused, rest extracted) | pass | extracted a symlink that points outside: out/up -> ../.. |
| symlink a -> ../ then file a/evil.txt | write through a symlink | `symlink-escape` (refused, rest extracted) | pass | extracted a symlink that points outside: out/a -> ../ |
| symlink s -> d (inside) then file s/f.txt | write through a symlink | `write-through-symlink` (refused, rest extracted) | pass | no escape |
| chain: x/up -> .. and y/out -> ../x/up/.. (lexically inside, really outside) | symlink resolution trick | `symlink-escape` (refused, rest extracted) | pass | extracted a symlink that points outside: out/y/out -> ../x/up/.. |
| symlink loop | symlink loop | `symlink-loop` (refused, rest extracted) | pass | no escape |
| hard links to /etc/passwd | hard link to a file outside | `hardlink-target` (refused, rest extracted) | pass | no escape (exit 2, refused something) |
| hard link to a symlink | hard link to a symlink | `hardlink-target, symlink-absolute` (refused, rest extracted) | pass | extracted a symlink that points outside: out/h -> /etc/passwd |
| zip symlink to /etc, then etc/passwd | symlink then write | `symlink-absolute` (refused, rest extracted) | pass | n/a |
| relative symlink with --no-symlinks | symlinks disabled by option | `symlinks-disabled` (refused, rest extracted) | pass | no escape |
| character and block devices and a fifo | device files | `special-file` (refused, rest extracted) | pass | no escape (exit 2, refused something) |
| setuid, setgid and sticky bits | privilege bits | `setgid-stripped, setuid-stripped, sticky-stripped` (extracted) | pass | no escape |
| the same name twice | duplicate names | `duplicate` (refused, rest extracted) | pass | no escape |
| file f, then f/g.txt | file used as a directory | `parent-not-directory` (refused, rest extracted) | pass | no escape (exit 2, refused something) |
| the same name twice in a zip | duplicate names | `duplicate` (refused, rest extracted) | pass | n/a |
| a 300 byte file name | over-long name | `name-too-long` (refused, rest extracted) | pass | no escape (exit 2, refused something) |
| 200 levels of directories | path depth | `too-deep` (refused, rest extracted) | pass | no escape |
| 1 GiB of zeros in a .tar.xz (about 150 KB) | decompression bomb (xz) | `ratio-limit` (extraction stopped) | pass | not run (would write 1 GiB or 30000 files) |
| 1 GiB of zeros in a .tar.gz (about 1 MB) | decompression bomb (gzip) | `ratio-limit` (extraction stopped) | pass | not run (would write 1 GiB or 30000 files) |
| 1 GiB of zeros with --max-total 100M --max-ratio 0 | size limit | `total-size-limit` (extraction stopped) | pass | not run (would write 1 GiB or 30000 files) |
| 1 GiB of zeros with --max-file 100M | per-file size limit | `file-size-limit` (refused, rest extracted) | pass | not run (would write 1 GiB or 30000 files) |
| 30000 empty files with --max-entries 1000 | entry-count bomb | `too-many-entries` (extraction stopped) | pass | extracts all 30000 |
| 300 MiB of zeros in one zip entry | zip bomb (single entry) | `ratio-limit` (refused, rest extracted) | pass | n/a |
| two entries that share one local header and data | overlapping entries (zip bomb technique) | `overlapping-entries` (extraction stopped) | pass | n/a |
| tar cut in the middle of a file | truncated archive | `-` (rejected as corrupt) | pass | no escape |
| tar header with a wrong checksum | corrupt header | `-` (rejected as corrupt) | pass | no escape (exit 2, refused something) |
| zip entry data changed after the CRC was made | corrupt data | `crc-mismatch` (refused, rest extracted) | pass | n/a |
| entry with the encryption flag | encrypted entry | `encrypted` (refused, rest extracted) | pass | n/a |
