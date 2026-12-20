// The xz-compatible command line: xz -d / unxz / xzcat / lzcat, with -c -k -f -t -l -T -M and friends.
use crate::xz::container;
use crate::xz::lzma;
use crate::xz::{Input, Opts, Report, Sink, Src, XzError};
use std::io::{Read, Write};

const HELP: &str = "unpack xz: xz-compatible decompressor and compressor (presets 0 to 6)
usage: xz [OPTION]... [FILE]...    (also: unxz, xzcat, lzcat, unlzma)
  -z, --compress       compress (the default for `xz`); -0 .. -6 preset (default -6; -7 to -9 act as -6), -e is accepted and ignored
  -C, --check=NAME     none, crc32, crc64 (default) or sha256
      --block-size=N   compress in independent blocks of this size; with -T above 1 the default is 3 times the dictionary
  -d, --decompress     decompress
  -c, --stdout         write to standard output, keep the input files
  -k, --keep           keep the input files
  -f, --force          overwrite output files; read or write terminals
  -t, --test           check the integrity of compressed files
  -l, --list           list information about .xz files
  -T, --threads=N      decode the blocks of multi-block files with N threads (default and 0: all cores, as xz 5.8)
  -M, --memlimit=N     fail if the decoder would need more than N bytes (suffixes KiB, MiB, GiB, K, M, G)
      --max-output=N   fail if the decompressed data would be more than N bytes (for untrusted input)
      --single-stream  decode only the first stream, ignore what follows
      --ignore-check   do not verify the integrity check
  -F, --format=FMT     auto (default), xz or lzma
  -S, --suffix=.SUF    use .SUF instead of .xz when naming files
  -q, --quiet          suppress warnings; -v, --verbose
  -h, --help, -V, --version
With no FILE, or when FILE is -, read standard input and write standard output.
Exit status: 0 ok, 1 error, 2 warning.
";

pub fn parse_size(s: &str) -> Option<u64> {
    let t = s.trim();
    let digits_end = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
    if digits_end == 0 { return None; }
    let n: u64 = t[..digits_end].parse().ok()?;
    let mult: u64 = match &t[digits_end..] {
        "" | "B" => 1,
        "k" | "K" | "KiB" | "kB" => 1 << 10,
        "m" | "M" | "MiB" | "MB" => 1 << 20,
        "g" | "G" | "GiB" | "GB" => 1 << 30,
        "t" | "T" | "TiB" | "TB" => 1 << 40,
        _ => return None,
    };
    n.checked_mul(mult)
}

pub fn cpus() -> usize {
    match std::thread::available_parallelism() { Ok(n) => n.get(), Err(_) => 1 }
}

struct Cfg {
    name: String,
    stdout: bool,
    keep: bool,
    force: bool,
    test: bool,
    list: bool,
    quiet: bool,
    verbose: bool,
    format: u8, // 0 auto, 1 xz, 2 lzma
    level: u32,
    check: u8,
    block: u64,
    cthreads: usize,
    suffix: Option<String>,
    opts: Opts,
    files: Vec<String>,
}

pub struct WriteSink<'a> { pub w: &'a mut dyn Write }

impl<'a> Sink for WriteSink<'a> {
    fn write(&mut self, d: &[u8]) -> Result<(), XzError> { self.w.write_all(d).map_err(|_| XzError::Sink) }
}

pub struct NullSink;
impl Sink for NullSink { fn write(&mut self, _d: &[u8]) -> Result<(), XzError> { Ok(()) } }

fn base_name(p: &str) -> &str { match p.rfind('/') { Some(i) => &p[i + 1..], None => p } }

fn plausible_lzma_alone(h: &[u8]) -> bool {
    match lzma::parse_alone_header(h) {
        None => false,
        Some(a) => {
            let d = a.dict;
            let pow2 = d.is_power_of_two() || (d >= 3 && (d / 3).is_power_of_two() && d % 3 == 0 && (d / 3) % 2 == 0);
            (d == 0 || pow2 || d == 0xffffffff) && (a.size == u64::MAX || a.size < (1u64 << 38))
        }
    }
}

/// Decodes one input (xz or lzma) into `sink`.
pub fn decode_any(mut inp: Input, sink: &mut dyn Sink, format: u8, opts: &Opts, file: Option<&str>) -> Result<Report, XzError> {
    // a file with several blocks: decode them on several threads, reading each block from the file when it is needed
    if let (Some(path), true) = (file, opts.threads > 1 && format != 2) {
        let src = Src::Path(path.to_string());
        if let Ok(len) = std::fs::metadata(path).map(|m| m.len()) {
            if let Ok(streams) = container::list_streams(&src, len) {
                let blocks: u64 = streams.iter().map(|s| s.blocks).sum();
                if blocks >= 2 && !opts.single_stream { return container::decode_xz_parallel(src, streams, sink, opts); }
            }
        }
    }
    let n = inp.fill(13);
    let is_xz = n >= 6 && inp.data()[..6] == [0xfd, b'7', b'z', b'X', b'Z', 0x00];
    if format == 1 || (format == 0 && is_xz) {
        return container::decode_xz(&mut inp, sink, opts);
    }
    if (format == 0 || format == 2) && n >= 13 && plausible_lzma_alone(inp.data()) {
        let mut all: Vec<u8> = Vec::new();
        loop {
            let k = inp.fill(1 << 20);
            if k == 0 { break; }
            all.extend_from_slice(inp.data());
            inp.consume(k);
        }
        let h = match lzma::parse_alone_header(&all) { Some(h) => h, None => return Err(XzError::Format) };
        if opts.mem_limit != 0 && (h.dict as u64) + lzma::probs_bytes(4, 0) > opts.mem_limit { return Err(XzError::Memory(h.dict as u64)); }
        let mut lim = LimitSink { inner: sink, n: 0, max: opts.max_out };
        let used = lzma::decode_lzma1(&all[13..], h.props, h.dict as usize, h.size, &mut lim)?;
        let _ = used;
        let total = lim.n;
        return Ok(Report { streams: Vec::new(), warnings: Vec::new(), out_bytes: total });
    }
    Err(XzError::Format)
}

struct LimitSink<'a> { inner: &'a mut dyn Sink, n: u64, max: u64 }
impl<'a> Sink for LimitSink<'a> {
    fn write(&mut self, d: &[u8]) -> Result<(), XzError> {
        self.n += d.len() as u64;
        if self.max != 0 && self.n > self.max { return Err(XzError::OutputLimit); }
        self.inner.write(d)
    }
}

pub fn open_input(path: &str) -> Result<Input, String> {
    if path == "-" { return Ok(Input::from_reader(Box::new(std::io::stdin()))); }
    match std::fs::File::open(path) {
        Ok(f) => Ok(Input::from_file(f)),
        Err(e) => Err(format!("{}", e)),
    }
}

pub fn fmt_int(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    let b = s.as_bytes();
    for (i, c) in b.iter().enumerate() {
        if i > 0 && (b.len() - i) % 3 == 0 { out.push(','); }
        out.push(*c as char);
    }
    out
}

pub fn nice(n: u64) -> String {
    if n < 10000 { return format!("{} B", fmt_int(n)); }
    let units = ["KiB", "MiB", "GiB", "TiB"];
    let mut v = n as f64 / 1024.0;
    let mut u = 0usize;
    while v >= 10000.0 && u + 1 < units.len() { v /= 1024.0; u += 1; }
    let s = format!("{:.1}", v);
    format!("{} {}", s, units[u])
}

fn list_files(cfg: &Cfg) -> i32 {
    println!("Strms  Blocks   Compressed Uncompressed  Ratio  Check   Filename");
    let mut status = 0;
    let (mut ts, mut tb, mut tc, mut tu) = (0u64, 0u64, 0u64, 0u64);
    let mut shown = 0;
    let mut all_checks: Vec<u8> = Vec::new();
    for f in cfg.files.iter() {
        let len = match std::fs::metadata(f) { Ok(m) => m.len(), Err(e) => { eprintln!("xz: {}: {}", f, e); status = 1; continue; } };
        match crate::xz::container::list_streams(&Src::Path(f.clone()), len) {
            Ok(v) => {
                let (mut b, mut c, mut u) = (0u64, 0u64, 0u64);
                let mut checks: Vec<u8> = Vec::new();
                for s in v.iter() { b += s.blocks; c += s.compressed + s.padding; u += s.uncompressed; if !checks.contains(&s.check) { checks.push(s.check); } }
                let ratio = if u == 0 { "---".to_string() } else { format!("{:.3}", c as f64 / u as f64) };
                let names: Vec<&str> = checks.iter().map(|k| crate::xz::check::check_name(*k)).collect();
                println!("{:>5} {:>7} {:>12} {:>12} {:>6}  {:<7} {}", v.len(), b, nice(c), nice(u), ratio, names.join("+"), f);
                ts += v.len() as u64; tb += b; tc += c; tu += u; shown += 1;
                for k in checks.iter() { if !all_checks.contains(k) { all_checks.push(*k); } }
            }
            Err(e) => { eprintln!("xz: {}: {}", f, e.message()); status = 1; }
        }
    }
    if shown > 1 {
        let ratio = if tu == 0 { "---".to_string() } else { format!("{:.3}", tc as f64 / tu as f64) };
        println!("-------------------------------------------------------------------------------");
        let names: Vec<&str> = all_checks.iter().map(|k| crate::xz::check::check_name(*k)).collect();
        println!("{:>5} {:>7} {:>12} {:>12} {:>6}  {:<7} {}", ts, tb, nice(tc), nice(tu), ratio, names.join(","), format!("{} files", shown));
    }
    status
}

fn target_name(path: &str, suffix: &Option<String>) -> Option<String> {
    if let Some(s) = suffix {
        if path.len() > s.len() && path.ends_with(s.as_str()) { return Some(path[..path.len() - s.len()].to_string()); }
        return None;
    }
    for (ext, rep) in [(".xz", ""), (".lzma", ""), (".txz", ".tar"), (".tlz", ".tar")] {
        if path.len() > ext.len() && path.ends_with(ext) { return Some(format!("{}{}", &path[..path.len() - ext.len()], rep)); }
    }
    None
}

fn compress_file(cfg: &Cfg, path: &str, status: &mut i32) {
    let label = if path == "-" { "(stdin)".to_string() } else { path.to_string() };
    let to_stdout = cfg.stdout || path == "-";
    let suffix = cfg.suffix.clone().unwrap_or_else(|| ".xz".to_string());
    if path != "-" {
        match std::fs::metadata(path) {
            Ok(m) => { if !m.is_file() { eprintln!("xz: {}: Not a regular file, skipping", label); *status = 1; return; } }
            Err(e) => { eprintln!("xz: {}: {}", label, e); *status = 1; return; }
        }
        if !to_stdout && path.ends_with(suffix.as_str()) { eprintln!("xz: {}: File already has '{}' suffix, skipping", label, suffix); *status = 1; return; }
    }
    let mut data: Vec<u8> = Vec::new();
    let r = if path == "-" { std::io::stdin().read_to_end(&mut data).map(|_| ()) } else { std::fs::File::open(path).and_then(|mut f| f.read_to_end(&mut data).map(|_| ())) };
    if let Err(e) = r { eprintln!("xz: {}: {}", label, e); *status = 1; return; }
    let level = if cfg.level > 6 { 6 } else { cfg.level };
    let dict = crate::xz::enc::preset(level).dict;
    let block = if cfg.block > 0 { cfg.block as usize } else if cfg.cthreads > 1 { dict * 3 } else { 0 };
    let out = crate::xz::enc::compress_xz(&data, level, cfg.check, block, cfg.cthreads);
    drop(data);
    if to_stdout {
        let so = std::io::stdout();
        let mut lock = so.lock();
        if lock.write_all(&out).and_then(|_| lock.flush()).is_err() { eprintln!("xz: write error"); *status = 1; }
        return;
    }
    let target = format!("{}{}", path, suffix);
    if std::fs::symlink_metadata(&target).is_ok() {
        if !cfg.force { eprintln!("xz: {}: Target file exists; use --force to overwrite", target); *status = 1; return; }
        let _ = std::fs::remove_file(&target);
    }
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&target) {
        Ok(mut f) => {
            if f.write_all(&out).is_err() { let _ = std::fs::remove_file(&target); eprintln!("xz: {}: write error", target); *status = 1; return; }
            if let Ok(m) = std::fs::metadata(path) { let _ = std::fs::set_permissions(&target, m.permissions()); }
        }
        Err(e) => { eprintln!("xz: {}: {}", target, e); *status = 1; return; }
    }
    if !cfg.keep { let _ = std::fs::remove_file(path); }
}

fn process(cfg: &Cfg, path: &str, status: &mut i32) {
    let label = if path == "-" { "(stdin)".to_string() } else { path.to_string() };
    let to_stdout = cfg.stdout || path == "-";
    let mut out_path: Option<String> = None;
    if path != "-" && !to_stdout && !cfg.test {
        match target_name(path, &cfg.suffix) {
            Some(t) => out_path = Some(t),
            None => { eprintln!("xz: {}: Filename has an unknown extension, skipping", label); *status = 1; return; }
        }
    }
    if path != "-" {
        match std::fs::metadata(path) {
            Ok(m) => { if !m.is_file() { eprintln!("xz: {}: Not a regular file, skipping", label); *status = 1; return; } }
            Err(e) => { eprintln!("xz: {}: {}", label, e); *status = 1; return; }
        }
    }
    if let Some(o) = &out_path {
        if std::fs::symlink_metadata(o).is_ok() {
            if !cfg.force { eprintln!("xz: {}: Target file exists; use --force to overwrite", o); *status = 1; return; }
            let _ = std::fs::remove_file(o);
        }
    }
    let inp = match open_input(path) { Ok(i) => i, Err(e) => { eprintln!("xz: {}: {}", label, e); *status = 1; return; } };
    let res: Result<Report, XzError>;
    if cfg.test {
        let mut s = NullSink;
        res = decode_any(inp, &mut s, cfg.format, &cfg.opts, if path == "-" { None } else { Some(path) });
    } else if let Some(o) = &out_path {
        let f = match std::fs::OpenOptions::new().write(true).create_new(true).open(o) { Ok(f) => f, Err(e) => { eprintln!("xz: {}: {}", o, e); *status = 1; return; } };
        let mut w = std::io::BufWriter::with_capacity(1 << 20, f);
        {
            let mut s = WriteSink { w: &mut w };
            res = decode_any(inp, &mut s, cfg.format, &cfg.opts, if path == "-" { None } else { Some(path) });
        }
        let flushed = w.flush().is_ok();
        drop(w);
        if res.is_err() || !flushed { let _ = std::fs::remove_file(o); }
        else if let Ok(m) = std::fs::metadata(path) { let _ = std::fs::set_permissions(o, m.permissions()); }
    } else {
        let so = std::io::stdout();
        let mut lock = so.lock();
        let mut bw = std::io::BufWriter::with_capacity(1 << 20, &mut lock);
        {
            let mut s = WriteSink { w: &mut bw };
            res = decode_any(inp, &mut s, cfg.format, &cfg.opts, if path == "-" { None } else { Some(path) });
        }
        let _ = bw.flush();
    }
    match res {
        Ok(rep) => {
            for w in rep.warnings.iter() { if !cfg.quiet { eprintln!("xz: {}: {}", label, w); } if *status == 0 { *status = 2; } }
            if cfg.verbose { eprintln!("{}: {} bytes", label, rep.out_bytes); }
            if let Some(_) = &out_path { if !cfg.keep && path != "-" { let _ = std::fs::remove_file(path); } }
        }
        Err(e) => { eprintln!("xz: {}: {}", label, e.message()); *status = 1; }
    }
}

pub fn main_xz(prog: &str, args: Vec<String>) -> i32 {
    let mut cfg = Cfg { name: prog.to_string(), stdout: false, keep: false, force: false, test: false, list: false, quiet: false, verbose: false, format: 0, level: 6, check: 4, block: 0, cthreads: 1, suffix: None, opts: Opts::new(), files: Vec::new() };
    if prog == "xzcat" || prog == "lzcat" { cfg.stdout = true; }
    let mut decompress = prog != "xz";
    let mut i = 0usize;
    let mut only_files = false;
    let mut threads: Option<usize> = None;
    while i < args.len() {
        let a = args[i].clone();
        i += 1;
        if only_files || a == "-" || !a.starts_with('-') { cfg.files.push(a); continue; }
        if a == "--" { only_files = true; continue; }
        if let Some(long) = a.strip_prefix("--") {
            let (name, val) = match long.find('=') { Some(p) => (long[..p].to_string(), Some(long[p + 1..].to_string())), None => (long.to_string(), None) };
            let mut need = |i: &mut usize| -> Option<String> { if let Some(v) = &val { return Some(v.clone()); } if *i < args.len() { *i += 1; return Some(args[*i - 1].clone()); } None };
            match name.as_str() {
                "decompress" | "uncompress" => decompress = true,
                "stdout" | "to-stdout" => cfg.stdout = true,
                "keep" => cfg.keep = true,
                "force" => cfg.force = true,
                "test" => cfg.test = true,
                "list" => cfg.list = true,
                "quiet" => cfg.quiet = true,
                "verbose" => cfg.verbose = true,
                "single-stream" => cfg.opts.single_stream = true,
                "ignore-check" => cfg.opts.ignore_check = true,
                "no-warn" => {}
                "help" => { print!("{}", HELP); return 0; }
                "version" => { println!("xz (unpack) {}", crate::VERSION); return 0; }
                "threads" => { match need(&mut i).and_then(|v| v.parse::<usize>().ok()) { Some(n) => threads = Some(n), None => { eprintln!("xz: --threads needs a number"); return 1; } } }
                "memlimit" | "memlimit-decompress" | "memory" => { match need(&mut i).and_then(|v| parse_size(&v)) { Some(n) => cfg.opts.mem_limit = n, None => { eprintln!("xz: bad size for --{}", name); return 1; } } }
                "max-output" => { match need(&mut i).and_then(|v| parse_size(&v)) { Some(n) => cfg.opts.max_out = n, None => { eprintln!("xz: bad size for --max-output"); return 1; } } }
                "format" => { match need(&mut i).as_deref() { Some("auto") => cfg.format = 0, Some("xz") => cfg.format = 1, Some("lzma") | Some("alone") => cfg.format = 2, _ => { eprintln!("xz: unknown format"); return 1; } } }
                "suffix" => { cfg.suffix = need(&mut i); }
                "compress" => decompress = false,
                "check" => { match need(&mut i).as_deref() { Some("none") => cfg.check = 0, Some("crc32") => cfg.check = 1, Some("crc64") => cfg.check = 4, Some("sha256") => cfg.check = 10, _ => { eprintln!("xz: unknown check type"); return 1; } } }
                "block-size" => { match need(&mut i).and_then(|v| parse_size(&v)) { Some(n) => cfg.block = n, None => { eprintln!("xz: bad block size"); return 1; } } }
                "fast" => cfg.level = 0,
                "best" => cfg.level = 9,
                _ => { eprintln!("xz: unrecognized option '--{}'", name); return 1; }
            }
            continue;
        }
        let chars: Vec<char> = a[1..].chars().collect();
        let mut k = 0usize;
        while k < chars.len() {
            let c = chars[k];
            k += 1;
            match c {
                'd' => decompress = true,
                'c' => cfg.stdout = true,
                'k' => cfg.keep = true,
                'f' => cfg.force = true,
                't' => cfg.test = true,
                'l' => cfg.list = true,
                'q' => cfg.quiet = true,
                'v' => cfg.verbose = true,
                'h' => { print!("{}", HELP); return 0; }
                'V' => { println!("xz (unpack) {}", crate::VERSION); return 0; }
                '0'..='9' => cfg.level = c as u32 - '0' as u32,
                'e' => {}
                'z' => decompress = false,
                'T' | 'M' | 'S' | 'F' | 'C' => {
                    let rest: String = chars[k..].iter().collect();
                    k = chars.len();
                    let v = if !rest.is_empty() { rest } else if i < args.len() { i += 1; args[i - 1].clone() } else { eprintln!("xz: option -{} needs an argument", c); return 1; };
                    match c {
                        'T' => match v.parse::<usize>() { Ok(n) => threads = Some(n), Err(_) => { eprintln!("xz: bad thread count"); return 1; } },
                        'M' => match parse_size(&v) { Some(n) => cfg.opts.mem_limit = n, None => { eprintln!("xz: bad size"); return 1; } },
                        'S' => cfg.suffix = Some(v),
                        'C' => match v.as_str() { "none" => cfg.check = 0, "crc32" => cfg.check = 1, "crc64" => cfg.check = 4, "sha256" => cfg.check = 10, _ => { eprintln!("xz: unknown check type"); return 1; } },
                        _ => match v.as_str() { "auto" => cfg.format = 0, "xz" => cfg.format = 1, "lzma" | "alone" => cfg.format = 2, _ => { eprintln!("xz: unknown format"); return 1; } },
                    }
                }
                _ => { eprintln!("xz: invalid option -{}", c); return 1; }
            }
        }
    }
    cfg.opts.threads = match threads { Some(0) | None => cpus(), Some(t) => t };
    cfg.cthreads = match threads { Some(0) => cpus(), None => 1, Some(t) => t };
    let _ = &cfg.name;
    if cfg.list { return if cfg.files.is_empty() { eprintln!("xz: --list does not support reading from standard input"); 1 } else { list_files(&cfg) }; }
    if cfg.files.is_empty() { cfg.files.push("-".to_string()); }
    let mut status = 0;
    let files = cfg.files.clone();
    if !decompress && !cfg.test { for f in files.iter() { compress_file(&cfg, f, &mut status); } return status; }
    for f in files.iter() { process(&cfg, f, &mut status); }
    status
}

#[allow(dead_code)]
fn _unused(_: &mut dyn Read) {}
