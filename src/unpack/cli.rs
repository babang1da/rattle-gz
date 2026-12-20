// `unpack ARCHIVE [-C DIR]` and `unpack check ARCHIVE [--json]`.
use super::json::esc;
use super::{Extractor, Limits};
use crate::cli_xz::parse_size;
use crate::inflate;
use crate::tar::TarReader;
use crate::xz::container;
use crate::xz::{Input, Opts, Sink, XzError};
use crate::zip;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

const HELP: &str = "unpack: safely unpack tar, tar.gz, tar.xz, tar.zst and zip archives
usage:
  unpack ARCHIVE [-C DIR] [OPTION]...     extract into DIR (default: the current directory)
  unpack check ARCHIVE [OPTION]...        read everything, write nothing, report what would be refused
  unpack xz [OPTION]... [FILE]...         the xz-compatible decompressor (also: xz, unxz, xzcat)
  unpack zstd -d [OPTION]... [FILE]...    the zstd-compatible decompressor (also: zstd, unzstd, zstdcat)
Formats are detected from the content: tar, tar.gz (.tgz), tar.xz (.txz), tar.zst (.tzst), zip. Use `unpack xz`, `unpack zstd` or `gz` for single files.
Options:
  -C, --directory DIR     extraction directory (created if missing)
      --json              print a machine-readable report on stdout
      --strict            stop at the first refused entry
      --overwrite         replace existing files (never follows symbolic links)
      --strip-components N  drop N leading path components
      --no-symlinks       refuse every symbolic link
      --max-entries N     default 1000000
      --max-total SIZE    bytes written in all, default 16G
      --max-file SIZE     bytes in one file, default 16G
      --max-ratio N       output bytes per input byte, judged after 64 MiB, default 1000 (0 = off)
      --max-memory SIZE   xz dictionary or zstd window memory limit, default 1G
  -j, --threads N         threads for decoding a multi-block .tar.xz (default: 4 or all cores if fewer)
      --format FMT        tar, tar.gz, tar.xz, tar.zst or zip instead of detecting
  -q, --quiet             print nothing but errors (and the JSON report with --json)
  -h, --help, -V, --version
Exit status: 0 all entries extracted, 3 some entries were refused, 1 error or limit reached, 2 usage.
A refused entry is never written. See docs/POLICY.md for the reason codes.
";

/// Collects the decoder's output into chunks of about 1 MiB and passes them to the thread that extracts.
struct PipeSink { tx: Option<std::sync::mpsc::SyncSender<Vec<u8>>>, buf: Vec<u8> }

impl Sink for PipeSink {
    fn write(&mut self, d: &[u8]) -> Result<(), XzError> {
        let mut i = 0usize;
        while i < d.len() {
            let room = (1usize << 20) - self.buf.len();
            let k = if d.len() - i < room { d.len() - i } else { room };
            self.buf.extend_from_slice(&d[i..i + k]);
            i += k;
            if self.buf.len() >= (1 << 20) { self.send()?; }
        }
        Ok(())
    }
    fn finish(&mut self) -> Result<(), XzError> { self.send() }
}

impl PipeSink {
    fn send(&mut self) -> Result<(), XzError> {
        if self.buf.is_empty() { return Ok(()); }
        let chunk = std::mem::replace(&mut self.buf, Vec::with_capacity(1 << 20));
        match &self.tx { Some(tx) => tx.send(chunk).map_err(|_| XzError::Sink), None => Err(XzError::Sink) }
    }
}

struct CountRead { inner: std::fs::File, n: Arc<AtomicU64> }

impl Read for CountRead {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let k = self.inner.read(buf)?;
        self.n.fetch_add(k as u64, Ordering::Relaxed);
        Ok(k)
    }
}

struct StdinRead { n: Arc<AtomicU64> }
impl Read for StdinRead {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let k = std::io::stdin().read(buf)?;
        self.n.fetch_add(k as u64, Ordering::Relaxed);
        Ok(k)
    }
}

fn detect(head: &[u8]) -> &'static str {
    if head.len() >= 4 && head[0] == b'P' && head[1] == b'K' && (head[2] == 3 || head[2] == 5) { return "zip"; }
    if head.len() >= 2 && head[0] == 0x1f && head[1] == 0x8b { return "tar.gz"; }
    if head.len() >= 6 && head[..6] == [0xfd, b'7', b'z', b'X', b'Z', 0x00] { return "tar.xz"; }
    if head.len() >= 3 && &head[..3] == b"BZh" { return "bzip2"; }
    if head.len() >= 4 && (head[..4] == [0x28, 0xb5, 0x2f, 0xfd] || (head[0] & 0xf0 == 0x50 && head[1..4] == [0x2a, 0x4d, 0x18])) { return "tar.zst"; }
    "tar"
}

fn mib(n: u64) -> String { format!("{:.1} MiB", n as f64 / 1048576.0) }

pub fn main_unpack(args: Vec<String>) -> i32 {
    let mut check = false;
    let mut json = false;
    let mut quiet = false;
    let mut dir = ".".to_string();
    let mut archive: Option<String> = None;
    let mut lim = Limits::default();
    let mut strict = false;
    let mut overwrite = false;
    let mut strip = 0usize;
    let mut mem = 1u64 << 30;
    let mut fmt: Option<String> = None;
    let mut threads = std::cmp::min(4, crate::cli_xz::cpus());
    let mut i = 0usize;
    if !args.is_empty() && args[0] == "check" { check = true; i = 1; }
    while i < args.len() {
        let a = args[i].clone();
        i += 1;
        let (name, inline) = match a.find('=') { Some(p) if a.starts_with("--") => (a[..p].to_string(), Some(a[p + 1..].to_string())), _ => (a.clone(), None) };
        let mut val = |i: &mut usize| -> Option<String> { if let Some(v) = &inline { return Some(v.clone()); } if *i < args.len() { *i += 1; Some(args[*i - 1].clone()) } else { None } };
        macro_rules! size_opt { ($dst:expr) => {{ match val(&mut i).and_then(|v| parse_size(&v)) { Some(n) => $dst = n, None => { eprintln!("unpack: {} needs a size such as 100M", name); return 2; } } }}; }
        match name.as_str() {
            "-h" | "--help" => { print!("{}", HELP); return 0; }
            "-V" | "--version" => { println!("unpack {}", crate::VERSION); return 0; }
            "-C" | "--directory" => { match val(&mut i) { Some(v) => dir = v, None => { eprintln!("unpack: -C needs a directory"); return 2; } } }
            "--json" => json = true,
            "-q" | "--quiet" => quiet = true,
            "--strict" => strict = true,
            "--overwrite" => overwrite = true,
            "--no-symlinks" => lim.allow_symlinks = false,
            "--strip-components" => { match val(&mut i).and_then(|v| v.parse::<usize>().ok()) { Some(n) => strip = n, None => { eprintln!("unpack: --strip-components needs a number"); return 2; } } }
            "--max-entries" => { match val(&mut i).and_then(|v| v.parse::<u64>().ok()) { Some(n) => lim.max_entries = n, None => { eprintln!("unpack: --max-entries needs a number"); return 2; } } }
            "--max-ratio" => { match val(&mut i).and_then(|v| v.parse::<u64>().ok()) { Some(n) => lim.max_ratio = n, None => { eprintln!("unpack: --max-ratio needs a number"); return 2; } } }
            "--max-total" => size_opt!(lim.max_total),
            "--max-file" => size_opt!(lim.max_file),
            "--max-memory" => size_opt!(mem),
            "--format" => { fmt = val(&mut i); }
            "-j" | "--threads" => { match val(&mut i).and_then(|v| v.parse::<usize>().ok()) { Some(n) if n >= 1 => threads = n, _ => { eprintln!("unpack: --threads needs a number of at least 1"); return 2; } } }
            _ if name.starts_with('-') && name != "-" => { eprintln!("unpack: unknown option {}; try `unpack --help'", name); return 2; }
            _ => { if archive.is_some() { eprintln!("unpack: one archive at a time; got {} and {}", archive.clone().unwrap_or_default(), a); return 2; } archive = Some(a); }
        }
    }
    let archive = match archive { Some(a) => a, None => { eprint!("{}", HELP); return 2; } };
    let counter = Arc::new(AtomicU64::new(0));
    // read the first bytes to detect the format
    let mut head = vec![0u8; 512];
    if archive != "-" {
        match std::fs::File::open(&archive) {
            Ok(mut f) => { let mut n = 0usize; while n < head.len() { match f.read(&mut head[n..]) { Ok(0) | Err(_) => break, Ok(k) => n += k } } head.truncate(n); }
            Err(e) => { eprintln!("unpack: {}: {}", archive, e); return 1; }
        }
    } else { head.clear(); }
    let mut format = match &fmt { Some(f) => f.clone(), None => detect(&head).to_string() };
    if archive == "-" && fmt.is_none() { eprintln!("unpack: reading from standard input needs --format"); return 2; }
    if format == "bzip2" { eprintln!("unpack: {}: {} archives are not supported (only tar, tar.gz, tar.xz, tar.zst and zip)", archive, format); return 1; }
    if format == "zstd" || format == "tzst" || format == "tar.zstd" { format = "tar.zst".to_string(); }
    if format == "tgz" { format = "tar.gz".to_string(); }
    if format == "txz" { format = "tar.xz".to_string(); }
    if !check {
        if let Err(e) = std::fs::create_dir_all(&dir) { eprintln!("unpack: cannot create {}: {}", dir, e); return 1; }
    }
    let root = if check { ".".to_string() } else { match std::fs::canonicalize(&dir) { Ok(p) => p.to_string_lossy().to_string(), Err(e) => { eprintln!("unpack: {}: {}", dir, e); return 1; } } };
    let mut ex = Extractor::new(&root, check, lim);
    ex.strict = strict;
    ex.overwrite = overwrite;
    ex.strip = strip;
    ex.in_bytes = counter.clone();
    let max_out = {
        let t = ex.lim.max_total;
        let extra = ex.lim.max_entries.saturating_mul(2048).saturating_add(1 << 20);
        t.saturating_add(extra)
    };
    let started = std::time::Instant::now();
    let result: Result<(), XzError> = (|| -> Result<(), XzError> {
        if format == "zip" {
            let (src, len) = if archive == "-" {
                let mut v = Vec::new();
                std::io::stdin().read_to_end(&mut v).map_err(|_| XzError::Truncated)?;
                let n = v.len() as u64;
                (zip::Src::Mem(Arc::new(v)), n)
            } else {
                let n = std::fs::metadata(&archive).map(|m| m.len()).map_err(|_| XzError::Truncated)?;
                (zip::Src::Path(archive.clone()), n)
            };
            counter.store(len, Ordering::Relaxed);
            let r = zip::extract_zip(src, len, &mut ex);
            return r;
        }
        let rd: Box<dyn Read + Send> = if archive == "-" { Box::new(StdinRead { n: counter.clone() }) } else {
            match std::fs::File::open(&archive) { Ok(f) => Box::new(CountRead { inner: f, n: counter.clone() }), Err(_) => return Err(XzError::Truncated) }
        };
        let mut inp = Input::from_reader(rd);
        // decoding and writing files run on two threads: the decoder hands chunks to the tar reader through a bounded queue
        let fmt = format.as_str();
        std::thread::scope(|sc| {
            let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(6);
            let exr = &mut ex;
            let consumer = sc.spawn(move || -> Result<(), XzError> {
                let mut tar = TarReader::new(exr);
                for chunk in rx { tar.write(&chunk)?; }
                tar.finish()
            });
            let mut pipe = PipeSink { tx: Some(tx), buf: Vec::with_capacity(1 << 20) };
            let dec: Result<(), XzError> = match fmt {
                "tar" => {
                    let mut r = Ok(());
                    loop {
                        let n = inp.fill(1 << 16);
                        if n == 0 { break; }
                        if let Err(e) = pipe.write(inp.data()) { r = Err(e); break; }
                        inp.consume(n);
                    }
                    r.and_then(|_| pipe.finish())
                }
                "tar.gz" => inflate::decode_gzip(&mut inp, &mut pipe, max_out).map(|_| ()),
                "tar.xz" => {
                    let mut o = Opts::new();
                    o.mem_limit = mem;
                    o.max_out = max_out;
                    o.threads = threads;
                    let mut done = None;
                    // several blocks: decode them on several threads (the file is read block by block)
                    if threads > 1 && archive != "-" {
                        let src = crate::xz::Src::Path(archive.clone());
                        if let Ok(len) = std::fs::metadata(&archive).map(|m| m.len()) {
                            if let Ok(streams) = container::list_streams(&src, len) {
                                if streams.iter().map(|s| s.blocks).sum::<u64>() >= 2 {
                                    counter.store(len, Ordering::Relaxed);
                                    done = Some(container::decode_xz_parallel(src, streams, &mut pipe, &o).map(|_| ()));
                                }
                            }
                        }
                    }
                    match done { Some(r) => r, None => container::decode_xz(&mut inp, &mut pipe, &o).map(|_| ()) }
                }
                "tar.zst" => {
                    // the decoder needs about 1.5 times the window size; --max-memory bounds it
                    let mut zo = crate::zstd::Opts::new();
                    zo.max_window = mem / 3 * 2;
                    zo.max_out = max_out;
                    crate::zstd::decode(&mut crate::cli_zstd::XzSrc(&mut inp), &mut crate::cli_zstd::XzOut(&mut pipe), &zo).map(|_| ()).map_err(crate::cli_zstd::to_xz)
                }
                _ => Err(XzError::Format),
            };
            pipe.tx = None; // closes the queue; the consumer finishes what it has
            let cons = match consumer.join() { Ok(r) => r, Err(_) => Err(XzError::Sink) };
            match (dec, cons) {
                (Err(e), _) if !matches!(e, XzError::Sink) => Err(e),
                (_, Err(e)) => Err(e),
                (r, Ok(())) => r,
            }
        })
    })();
    ex.finish();
    let secs = started.elapsed().as_secs_f64();
    let r = &ex.rep;
    let (status, err_msg): (&str, Option<String>) = match (&result, &r.aborted) {
        (_, Some((reason, detail))) => ("aborted", Some(format!("{}: {}", reason, detail))),
        (Err(e), None) => ("error", Some(e.message())),
        (Ok(()), None) => (if r.refused > 0 { "refused" } else { "ok" }, None),
    };
    if json {
        let mut o = String::new();
        o.push_str("{\n");
        o.push_str(&format!("  \"archive\": {},\n  \"format\": {},\n  \"mode\": {},\n  \"status\": {},\n", esc(&archive), esc(&format), esc(if check { "check" } else { "extract" }), esc(status)));
        o.push_str(&format!("  \"entries\": {},\n  \"extracted\": {},\n  \"refused\": {},\n  \"neutralised\": {},\n  \"bytes_written\": {},\n  \"bytes_read\": {},\n", r.entries, r.extracted, r.refused, r.neutralised, r.bytes, counter.load(Ordering::Relaxed)));
        o.push_str(&format!("  \"seconds\": {:.3},\n", secs));
        o.push_str(&format!("  \"limits\": {{\"max_entries\": {}, \"max_total\": {}, \"max_file\": {}, \"max_ratio\": {}}},\n", ex.lim.max_entries, ex.lim.max_total, ex.lim.max_file, ex.lim.max_ratio));
        match &r.aborted {
            Some((reason, detail)) => o.push_str(&format!("  \"abort\": {{\"reason\": {}, \"detail\": {}}},\n", esc(reason), esc(detail))),
            None => o.push_str("  \"abort\": null,\n"),
        }
        match (&result, &r.aborted) {
            (Err(e), None) => o.push_str(&format!("  \"error\": {},\n", esc(&e.message()))),
            _ => o.push_str("  \"error\": null,\n"),
        }
        o.push_str("  \"records\": [");
        for (k, rec) in r.records.iter().enumerate() {
            if k > 0 { o.push(','); }
            o.push_str(&format!("\n    {{\"name\": {}, \"type\": {}, \"action\": {}, \"reason\": {}, \"detail\": {}}}", esc(&rec.name), esc(rec.kind), esc(rec.action), esc(rec.reason), esc(&rec.detail)));
        }
        o.push_str(if r.records.is_empty() { "]\n}\n" } else { "\n  ]\n}\n" });
        print!("{}", o);
    } else if !quiet || status == "error" || status == "aborted" {
        for rec in r.records.iter() { eprintln!("  {:<11} {}  [{}] {}", rec.action, rec.name, rec.reason, rec.detail); }
        if let Some(m) = &err_msg { eprintln!("unpack: {}: {}", archive, m); }
        if !quiet {
            let verb = if check { "would extract" } else { "extracted" };
            let stopped = if status == "aborted" { "STOPPED EARLY, " } else { "" };
            eprintln!("unpack: {}: {}{} {} of {} entries ({} written), refused {}, neutralised {} [{:.2}s]", archive, stopped, verb, r.extracted, r.entries, mib(r.bytes), r.refused, r.neutralised, secs);
        }
    }
    match status { "ok" => 0, "refused" => 3, _ => 1 }
}
