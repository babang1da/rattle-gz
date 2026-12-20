// The zstd-compatible command line: zstd -d / unzstd / zstdcat, with -c -k -f -t -l -D --long --memory and friends.
use crate::cli_xz::{fmt_int, nice, parse_size};
use crate::zstd::{self, Opts, Reader, Report, Sink, Source, ZError};
use std::io::{IsTerminal, Write};

/// Glue for `unpack`'s extractor, which reads through the xz module's input type and writes to its sink type.
pub struct XzSrc<'a>(pub &'a mut crate::xz::Input);
impl<'a> Source for XzSrc<'a> {
    fn fill(&mut self, want: usize) -> usize { self.0.fill(want) }
    fn data(&self) -> &[u8] { self.0.data() }
    fn consume(&mut self, n: usize) { self.0.consume(n) }
    fn offset(&self) -> u64 { self.0.offset() }
}
pub struct XzOut<'a>(pub &'a mut dyn crate::xz::Sink);
impl<'a> Sink for XzOut<'a> {
    fn write(&mut self, d: &[u8]) -> Result<(), ZError> { self.0.write(d).map_err(|_| ZError::Sink) }
    fn finish(&mut self) -> Result<(), ZError> { self.0.finish().map_err(|_| ZError::Sink) }
}
pub fn to_xz(e: ZError) -> crate::xz::XzError {
    use crate::xz::XzError;
    match e {
        ZError::Format => XzError::Format,
        ZError::Corrupt(w) => XzError::Corrupt(w),
        ZError::Truncated => XzError::Truncated,
        ZError::Memory(n) => XzError::Memory(n),
        ZError::OutputLimit => XzError::OutputLimit,
        ZError::Sink => XzError::Sink,
    }
}

struct WriteSink<'a> { w: &'a mut dyn Write }
impl<'a> Sink for WriteSink<'a> {
    fn write(&mut self, d: &[u8]) -> Result<(), ZError> { self.w.write_all(d).map_err(|_| ZError::Sink) }
}
struct NullSink;
impl Sink for NullSink { fn write(&mut self, _d: &[u8]) -> Result<(), ZError> { Ok(()) } }

fn open_input(path: &str) -> Result<Reader, String> {
    if path == "-" { return Ok(Reader::new(Box::new(std::io::stdin()))); }
    match std::fs::File::open(path) {
        Ok(f) => Ok(Reader::new(Box::new(f))),
        Err(e) => Err(format!("{}", e)),
    }
}

const HELP: &str = "unpack zstd: zstd-compatible decompressor (compression is not implemented)
usage: zstd -d [OPTION]... [FILE]...    (also: unzstd, zstdcat)
  -d, --decompress     decompress (required for `zstd`; the default for unzstd and zstdcat)
  -c, --stdout         write to standard output, keep the input files
  -k, --keep           keep the input files (the default)
      --rm             remove the input file after a successful decompression
  -f, --force          overwrite output files; write to a terminal
  -t, --test           check the integrity of compressed files
  -l, --list           list information about .zst files
  -o FILE              write the output to FILE
  -D FILE              use FILE as the dictionary
      --long[=N]       accept frames with a window of up to 2^N bytes (default 27 = 128 MiB; at most 31)
      --memory=SIZE    accept frames with a window of up to SIZE bytes (suffixes KiB, MiB, GiB, K, M, G)
      --max-output=N   fail if the decompressed data would be more than N bytes (for untrusted input)
  -q, --quiet          suppress warnings; -v, --verbose
  -h, --help, -V, --version
With no FILE, or when FILE is -, read standard input and write standard output.
Exit status: 0 ok, 1 error.
";

struct Cfg {
    stdout: bool,
    keep: bool,
    rm: bool,
    force: bool,
    test: bool,
    list: bool,
    quiet: bool,
    verbose: bool,
    out_file: Option<String>,
    opts: Opts,
    files: Vec<String>,
}

fn target_name(path: &str) -> Option<String> {
    for (ext, rep) in [(".zst", ""), (".tzst", ".tar"), (".zstd", "")] {
        if path.len() > ext.len() && path.ends_with(ext) { return Some(format!("{}{}", &path[..path.len() - ext.len()], rep)); }
    }
    None
}

pub fn message(e: &ZError) -> String { e.message() }

fn list_files(cfg: &Cfg) -> i32 {
    println!("Frames  Skips  Compressed  Uncompressed  Ratio  Check  Filename");
    let mut status = 0;
    let (mut tf, mut ts, mut tc, mut tu, mut shown) = (0u64, 0u64, 0u64, 0u64, 0u64);
    for f in cfg.files.iter() {
        let mut o = Opts::new();
        o.max_window = u64::MAX;
        o.scan_only = true;
        let mut inp = match open_input(f) { Ok(i) => i, Err(e) => { eprintln!("zstd: {}: {}", f, e); status = 1; continue; } };
        let mut rep = match zstd::decode(&mut inp, &mut NullSink, &o) { Ok(r) => r, Err(e) => { eprintln!("zstd: {}: {}", f, message(&e)); status = 1; continue; } };
        if rep.frames.iter().any(|x| x.out.is_none()) {
            // some frame does not say how big it is: decode to count
            let mut o2 = Opts::new();
            o2.max_window = u64::MAX;
            let mut inp = match open_input(f) { Ok(i) => i, Err(e) => { eprintln!("zstd: {}: {}", f, e); status = 1; continue; } };
            rep = match zstd::decode(&mut inp, &mut NullSink, &o2) { Ok(r) => r, Err(e) => { eprintln!("zstd: {}: {}", f, message(&e)); status = 1; continue; } };
        }
        let frames = rep.frames.iter().filter(|x| !x.skippable).count() as u64;
        let skips = rep.frames.iter().filter(|x| x.skippable).count() as u64;
        let comp: u64 = rep.frames.iter().map(|x| x.comp).sum();
        let unc: u64 = rep.frames.iter().map(|x| x.out.unwrap_or(0)).sum();
        let check = if rep.frames.iter().any(|x| !x.skippable && x.checksum) { "XXH64" } else { "None" };
        let ratio = if comp == 0 || unc == 0 { "---".to_string() } else { format!("{:.3}", unc as f64 / comp as f64) };
        println!("{:>6} {:>6} {:>11} {:>13} {:>6}  {:<5}  {}", frames, skips, nice(comp), nice(unc), ratio, check, f);
        tf += frames; ts += skips; tc += comp; tu += unc; shown += 1;
    }
    if shown > 1 {
        let ratio = if tc == 0 || tu == 0 { "---".to_string() } else { format!("{:.3}", tu as f64 / tc as f64) };
        println!("{:>6} {:>6} {:>11} {:>13} {:>6}  {:<5}  {} files", tf, ts, nice(tc), nice(tu), ratio, "", shown);
    }
    let _ = fmt_int(0);
    status
}

fn process(cfg: &Cfg, path: &str, status: &mut i32) {
    let label = if path == "-" { "(stdin)".to_string() } else { path.to_string() };
    let to_stdout = (cfg.stdout || path == "-") && cfg.out_file.is_none();
    let mut out_path: Option<String> = cfg.out_file.clone();
    if path != "-" && out_path.is_none() && !to_stdout && !cfg.test {
        match target_name(path) {
            Some(t) => out_path = Some(t),
            None => { eprintln!("zstd: {}: unknown suffix -- ignored", label); *status = 1; return; }
        }
    }
    if path != "-" {
        match std::fs::metadata(path) {
            Ok(m) => { if !m.is_file() { eprintln!("zstd: {}: is not a regular file -- ignored", label); *status = 1; return; } }
            Err(e) => { eprintln!("zstd: {}: {}", label, e); *status = 1; return; }
        }
    }
    if to_stdout && !cfg.test && !cfg.force && std::io::stdout().is_terminal() {
        eprintln!("zstd: refusing to write decompressed data to a terminal (use -f to force)");
        *status = 1;
        return;
    }
    if let Some(o) = &out_path {
        if std::fs::symlink_metadata(o).is_ok() {
            if !cfg.force { eprintln!("zstd: {}: already exists; not overwritten (use -f)", o); *status = 1; return; }
            let _ = std::fs::remove_file(o);
        }
    }
    let mut inp = match open_input(path) { Ok(i) => i, Err(e) => { eprintln!("zstd: {}: {}", label, e); *status = 1; return; } };
    let res: Result<Report, ZError>;
    if cfg.test {
        res = zstd::decode(&mut inp, &mut NullSink, &cfg.opts);
    } else if let Some(o) = &out_path {
        let f = match std::fs::OpenOptions::new().write(true).create_new(true).open(o) { Ok(f) => f, Err(e) => { eprintln!("zstd: {}: {}", o, e); *status = 1; return; } };
        let mut w = std::io::BufWriter::with_capacity(1 << 20, f);
        {
            let mut s = WriteSink { w: &mut w };
            res = zstd::decode(&mut inp, &mut s, &cfg.opts);
        }
        let flushed = w.flush().is_ok();
        drop(w);
        if res.is_err() || !flushed { let _ = std::fs::remove_file(o); }
        else if path != "-" { if let Ok(m) = std::fs::metadata(path) { let _ = std::fs::set_permissions(o, m.permissions()); } }
    } else {
        let so = std::io::stdout();
        let mut lock = so.lock();
        let mut bw = std::io::BufWriter::with_capacity(1 << 20, &mut lock);
        {
            let mut s = WriteSink { w: &mut bw };
            res = zstd::decode(&mut inp, &mut s, &cfg.opts);
        }
        let _ = bw.flush();
    }
    match res {
        Ok(rep) => {
            if cfg.verbose && !cfg.quiet { eprintln!("{}: {} bytes", label, rep.out_bytes); }
            if cfg.rm && out_path.is_some() && path != "-" && !cfg.keep { let _ = std::fs::remove_file(path); }
        }
        Err(e) => { if !cfg.quiet || true { eprintln!("zstd: {}: {}", label, message(&e)); } *status = 1; }
    }
}

pub fn main_zstd(prog: &str, args: Vec<String>) -> i32 {
    let mut cfg = Cfg { stdout: false, keep: true, rm: false, force: false, test: false, list: false, quiet: false, verbose: false, out_file: None, opts: Opts::new(), files: Vec::new() };
    if prog == "zstdcat" { cfg.stdout = true; }
    let mut decompress = prog != "zstd";
    let mut dict_path: Option<String> = None;
    let mut i = 0usize;
    let mut only_files = false;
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
                "rm" => { cfg.rm = true; cfg.keep = false; }
                "force" => cfg.force = true,
                "test" => cfg.test = true,
                "list" => cfg.list = true,
                "quiet" => cfg.quiet = true,
                "verbose" => cfg.verbose = true,
                "no-progress" | "no-check" | "check" | "sparse" | "no-sparse" | "single-thread" => {}
                "help" => { print!("{}", HELP); return 0; }
                "version" => { println!("zstd (unpack) {}", crate::VERSION); return 0; }
                "long" => {
                    let n = match &val { None => 27u32, Some(v) => match v.parse::<u32>() { Ok(n) if (10..=31).contains(&n) => n, _ => { eprintln!("zstd: --long needs a window log between 10 and 31"); return 1; } } };
                    cfg.opts.max_window = 1u64 << n;
                }
                "memory" => { match need(&mut i).and_then(|v| parse_size(&v)) { Some(n) => cfg.opts.max_window = n, None => { eprintln!("zstd: bad size for --memory"); return 1; } } }
                "max-output" => { match need(&mut i).and_then(|v| parse_size(&v)) { Some(n) => cfg.opts.max_out = n, None => { eprintln!("zstd: bad size for --max-output"); return 1; } } }
                "output" => { cfg.out_file = need(&mut i); }
                "dict" => { dict_path = need(&mut i); }
                _ => { eprintln!("zstd: unrecognized option '--{}'", name); return 1; }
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
                'h' | 'H' => { print!("{}", HELP); return 0; }
                'V' => { println!("zstd (unpack) {}", crate::VERSION); return 0; }
                'z' => decompress = false,
                '0'..='9' | 'T' | 'B' => {}
                'o' | 'D' | 'M' => {
                    let rest: String = chars[k..].iter().collect();
                    k = chars.len();
                    let v = if !rest.is_empty() { rest } else if i < args.len() { i += 1; args[i - 1].clone() } else { eprintln!("zstd: option -{} needs an argument", c); return 1; };
                    match c {
                        'o' => cfg.out_file = Some(v),
                        'D' => dict_path = Some(v),
                        _ => match parse_size(&v) { Some(n) => cfg.opts.max_window = n, None => { eprintln!("zstd: bad size"); return 1; } },
                    }
                }
                _ => { eprintln!("zstd: invalid option -{}", c); return 1; }
            }
        }
    }
    if let Some(p) = dict_path {
        let raw = match std::fs::read(&p) { Ok(r) => r, Err(e) => { eprintln!("zstd: {}: {}", p, e); return 1; } };
        match zstd::parse_dict(&raw) { Ok(d) => cfg.opts.dict = Some(d), Err(e) => { eprintln!("zstd: {}: bad dictionary: {}", p, message(&e)); return 1; } }
    }
    if cfg.list { return if cfg.files.is_empty() { eprintln!("zstd: --list does not support reading from standard input"); 1 } else { list_files(&cfg) }; }
    if !decompress && !cfg.test {
        eprintln!("zstd: compression is not implemented in this build; use -d");
        return 1;
    }
    if cfg.files.is_empty() { cfg.files.push("-".to_string()); }
    let mut status = 0;
    let files = cfg.files.clone();
    for f in files.iter() { process(&cfg, f, &mut status); }
    status
}
