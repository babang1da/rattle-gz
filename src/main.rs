// gz: a gzip-compatible compressor and decompressor. Decompression and compression of the deflate data
// run the verified zlib example of anthropics/rattle. This file is the command line around it.
mod crc32;
mod engine;
mod gzip;
mod zstd;

use crc32::Crc;
use engine::{DecErr, Format, Params};
use std::io::{IsTerminal, Read, Write};

const VERSION: &str = "0.2.0";

const HELP: &str = "gz 0.2.0: gzip-compatible compression on a proved deflate decoder
usage: gz [OPTION]... [FILE]...
  -d, --decompress     decompress (also: gunzip, zcat)
  -c, --stdout         write to standard output, keep the input files
  -k, --keep           keep the input files
  -f, --force          overwrite output files, and read or write terminals
  -t, --test           check the integrity of compressed files
  -l, --list           list sizes of compressed files (-v adds method, crc and date)
  -1 .. -9             compression level (--fast = -1, --best = -9, default -6); --level N takes 0 to 10
  -r, --recursive      walk directories
  -S, --suffix SUF     use suffix SUF instead of .gz
  -n, --no-name        do not save the file name and time when compressing; do not restore them when decompressing
  -N, --name           restore the saved name and time when decompressing
  -p, --processes N    threads (default: all cores)
  -b, --blocksize KiB  compress in independent blocks of this size (default 4096; 0 = one block); N > 1 threads need blocks
      --format FMT     gzip (default), zlib, raw (deflate), or zstd (decompression only: -d, -t)
      --max-output N   fail if decompressed data would exceed N bytes (K, M, G suffixes); for untrusted input
  -q, --quiet          suppress warnings
  -v, --verbose        print the name and compression ratio of each file
  -h, --help           this text
  -V, --version        version
With no FILE, or when FILE is -, read standard input and write standard output.
Exit status: 0 ok, 1 error, 2 warning.
";

struct Opts {
    decompress: bool,
    to_stdout: bool,
    keep: bool,
    force: bool,
    test: bool,
    list: bool,
    verbose: bool,
    quiet: bool,
    recursive: bool,
    no_name: bool,
    restore_name: bool,
    level: u8,
    suffix: Option<String>,
    threads: usize,
    block_kib: usize,
    fmt: Format,
    max_out: u64,
    files: Vec<String>,
}

struct Ctx {
    o: Opts,
    crc: Crc,
    status: i32, // 0, 2 (warning) or 1 (error)
    listed: u32,
    total_c: u64,
    total_u: u64,
}

impl Ctx {
    fn warn(&mut self, msg: &str) {
        if !self.o.quiet {
            eprintln!("gz: {}", msg);
        }
        if self.status == 0 {
            self.status = 2;
        }
    }
    fn fail(&mut self, msg: &str) {
        eprintln!("gz: {}", msg);
        self.status = 1;
    }
}

fn parse_size(s: &str) -> Option<u64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    let (digits, mult) = match t.as_bytes()[t.len() - 1] {
        b'k' | b'K' => (&t[..t.len() - 1], 1u64 << 10),
        b'm' | b'M' => (&t[..t.len() - 1], 1u64 << 20),
        b'g' | b'G' => (&t[..t.len() - 1], 1u64 << 30),
        b't' | b'T' => (&t[..t.len() - 1], 1u64 << 40),
        _ => (t, 1u64),
    };
    let n: u64 = digits.parse().ok()?;
    n.checked_mul(mult)
}

fn base_name(p: &str) -> &str {
    match p.rfind('/') {
        Some(i) => &p[i + 1..],
        None => p,
    }
}

fn cpus() -> usize {
    match std::thread::available_parallelism() {
        Ok(n) => n.get(),
        Err(_) => 1,
    }
}

fn print_version() {
    println!("gz {}", VERSION);
    println!("deflate and inflate: the verified zlib example of anthropics/rattle (commit 3237c1496), Apache-2.0");
}

fn usage_error(msg: &str) -> i32 {
    eprintln!("gz: {}", msg);
    eprintln!("Try `gz --help' for more information.");
    1
}

fn parse(args: Vec<String>) -> Result<Opts, i32> {
    let argv0 = base_name(&args[0]).to_string();
    let mut o = Opts {
        decompress: argv0.contains("gunzip") || argv0.contains("zcat") || argv0 == "ungz",
        to_stdout: argv0.contains("zcat"),
        keep: false,
        force: false,
        test: false,
        list: false,
        verbose: false,
        quiet: false,
        recursive: false,
        no_name: false,
        restore_name: false,
        level: 6,
        suffix: None,
        threads: 0,
        block_kib: 4096,
        fmt: Format::Gzip,
        max_out: u64::MAX,
        files: Vec::new(),
    };
    let mut i = 1;
    let mut only_files = false;
    while i < args.len() {
        let a = args[i].clone();
        i += 1;
        if only_files || a == "-" || !a.starts_with('-') {
            o.files.push(a);
            continue;
        }
        if a == "--" {
            only_files = true;
            continue;
        }
        if let Some(long) = a.strip_prefix("--") {
            let (name, inline) = match long.find('=') {
                Some(p) => (&long[..p], Some(long[p + 1..].to_string())),
                None => (long, None),
            };
            let mut value = |what: &str| -> Result<String, i32> {
                if let Some(v) = inline.clone() {
                    return Ok(v);
                }
                if i < args.len() {
                    i += 1;
                    return Ok(args[i - 1].clone());
                }
                Err(usage_error(&format!("option '--{}' requires an argument ({})", name, what)))
            };
            match name {
                "decompress" | "uncompress" => o.decompress = true,
                "stdout" | "to-stdout" => o.to_stdout = true,
                "keep" => o.keep = true,
                "force" => o.force = true,
                "test" => o.test = true,
                "list" => o.list = true,
                "verbose" => o.verbose = true,
                "quiet" | "silent" => o.quiet = true,
                "recursive" => o.recursive = true,
                "no-name" => o.no_name = true,
                "name" => o.restore_name = true,
                "fast" => o.level = 1,
                "best" => o.level = 9,
                "help" => {
                    print!("{}", HELP);
                    return Err(0);
                }
                "version" => {
                    print_version();
                    return Err(0);
                }
                "suffix" => o.suffix = Some(value("suffix")?),
                "processes" => {
                    let v = value("count")?;
                    match v.parse::<usize>() {
                        Ok(n) if n >= 1 => o.threads = n,
                        _ => return Err(usage_error(&format!("invalid number of processes: {}", v))),
                    }
                }
                "blocksize" => {
                    let v = value("KiB")?;
                    match v.parse::<usize>() {
                        Ok(n) => o.block_kib = n,
                        _ => return Err(usage_error(&format!("invalid block size: {}", v))),
                    }
                }
                "format" => {
                    let v = value("gzip|zlib|raw|zstd")?;
                    o.fmt = match v.as_str() {
                        "gzip" => Format::Gzip,
                        "zlib" => Format::Zlib,
                        "raw" | "deflate" => Format::Raw,
                        "zstd" | "zst" => Format::Zstd,
                        _ => return Err(usage_error(&format!("unknown format '{}': use gzip, zlib, raw or zstd", v))),
                    };
                }
                "level" => {
                    let v = value("0-10")?;
                    match v.parse::<u8>() {
                        Ok(n) if n <= 10 => o.level = n,
                        _ => return Err(usage_error(&format!("invalid level: {} (0 to 10)", v))),
                    }
                }
                "max-output" => {
                    let v = value("bytes")?;
                    match parse_size(&v) {
                        Some(n) => o.max_out = n,
                        None => return Err(usage_error(&format!("invalid size: {}", v))),
                    }
                }
                _ => return Err(usage_error(&format!("unrecognized option '--{}'", name))),
            }
            continue;
        }
        // short options, possibly combined: -dkf9, -p4, -S.z
        let chars: Vec<char> = a.chars().skip(1).collect();
        let mut k = 0;
        while k < chars.len() {
            let c = chars[k];
            k += 1;
            match c {
                'd' => o.decompress = true,
                'c' => o.to_stdout = true,
                'k' => o.keep = true,
                'f' => o.force = true,
                't' => o.test = true,
                'l' => o.list = true,
                'v' => o.verbose = true,
                'q' => o.quiet = true,
                'r' => o.recursive = true,
                'n' => o.no_name = true,
                'N' => o.restore_name = true,
                'z' => o.fmt = Format::Zlib,
                '0'..='9' => o.level = (c as u8) - b'0',
                'h' => {
                    print!("{}", HELP);
                    return Err(0);
                }
                'V' => {
                    print_version();
                    return Err(0);
                }
                'S' | 'p' | 'b' => {
                    let v: String = if k < chars.len() {
                        let s: String = chars[k..].iter().collect();
                        k = chars.len();
                        s
                    } else if i < args.len() {
                        i += 1;
                        args[i - 1].clone()
                    } else {
                        return Err(usage_error(&format!("option requires an argument -- '{}'", c)));
                    };
                    if c == 'S' {
                        o.suffix = Some(v);
                    } else if c == 'p' {
                        match v.parse::<usize>() {
                            Ok(n) if n >= 1 => o.threads = n,
                            _ => return Err(usage_error(&format!("invalid number of processes: {}", v))),
                        }
                    } else {
                        match v.parse::<usize>() {
                            Ok(n) => o.block_kib = n,
                            _ => return Err(usage_error(&format!("invalid block size: {}", v))),
                        }
                    }
                }
                _ => return Err(usage_error(&format!("invalid option -- '{}'", c))),
            }
        }
    }
    if o.threads == 0 {
        o.threads = cpus();
    }
    if let Some(s) = &o.suffix {
        if s.is_empty() {
            return Err(usage_error("invalid suffix ''"));
        }
    }
    if o.fmt == Format::Zstd && !(o.decompress || o.test || o.list) {
        return Err(usage_error("--format zstd: only decompression is implemented (use -d or -t)"));
    }
    Ok(o)
}

fn default_suffix(fmt: Format) -> &'static str {
    match fmt {
        Format::Gzip => ".gz",
        Format::Zlib => ".zz",
        Format::Raw => ".deflate",
        Format::Zstd => ".zst",
    }
}

fn suffix_of(o: &Opts) -> String {
    match &o.suffix {
        Some(s) => s.clone(),
        None => default_suffix(o.fmt).to_string(),
    }
}

/// The name that `path` has without a compression suffix.
fn strip_suffix(o: &Opts, path: &str) -> Option<String> {
    let mut list: Vec<(String, String)> = Vec::new();
    match &o.suffix {
        Some(s) => list.push((s.clone(), String::new())),
        None => match o.fmt {
            Format::Gzip => {
                for s in [".gz", ".z", "-gz", "-z", "_z"] {
                    list.push((s.to_string(), String::new()));
                }
                list.push((".tgz".to_string(), ".tar".to_string()));
                list.push((".taz".to_string(), ".tar".to_string()));
            }
            Format::Zlib => list.push((".zz".to_string(), String::new())),
            Format::Raw => list.push((".deflate".to_string(), String::new())),
            Format::Zstd => {
                list.push((".zst".to_string(), String::new()));
                list.push((".tzst".to_string(), ".tar".to_string()));
            }
        },
    }
    for (suf, rep) in list {
        if path.len() > suf.len() && path.ends_with(suf.as_str()) {
            return Some(format!("{}{}", &path[..path.len() - suf.len()], rep));
        }
    }
    None
}

fn read_stdin() -> Result<Vec<u8>, std::io::Error> {
    let mut v = Vec::new();
    std::io::stdin().read_to_end(&mut v)?;
    Ok(v)
}

fn write_stdout(data: &[u8]) -> Result<(), std::io::Error> {
    let mut out = std::io::stdout();
    out.write_all(data)?;
    out.flush()
}

fn dec_message(e: &DecErr) -> String {
    match e {
        DecErr::NotGzip => "not in gzip format".to_string(),
        DecErr::Method => "unknown compression method".to_string(),
        DecErr::Flags(f) => format!("has flags 0x{:x} -- not supported", f),
        DecErr::Truncated => "unexpected end of file".to_string(),
        DecErr::HeaderCrc => "header crc error".to_string(),
        DecErr::Crc => "crc error".to_string(),
        DecErr::Length => "length error".to_string(),
        DecErr::Corrupt => "invalid compressed data--format violated, or the data is truncated".to_string(),
        DecErr::TooBig => "decompressed data exceeds --max-output".to_string(),
        DecErr::Zstd(m) => m.clone(),
    }
}

fn percent(total_in: u64, total_out: u64) -> String {
    // gzip's ratio: how much smaller the compressed form is
    if total_in == 0 {
        return "0.0%".to_string();
    }
    let r = (total_in as f64 - total_out as f64) * 100.0 / total_in as f64;
    format!("{:.1}%", r)
}

fn mtime_of(meta: &std::fs::Metadata) -> u32 {
    match meta.modified() {
        Ok(t) => match t.duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => {
                let s = d.as_secs();
                if s > u32::MAX as u64 { 0 } else { s as u32 }
            }
            Err(_) => 0,
        },
        Err(_) => 0,
    }
}

fn params<'a>(o: &Opts, mtime: u32, name: Option<&'a [u8]>) -> Params<'a> {
    Params { level: o.level, threads: o.threads, block: o.block_kib * 1024, mtime, name }
}

fn stream(ctx: &mut Ctx) {
    let input = match read_stdin() {
        Ok(v) => v,
        Err(e) => {
            ctx.fail(&format!("stdin: {}", e));
            return;
        }
    };
    if ctx.o.list {
        list_one(ctx, "stdin", &input, "stdout", input.len() as u64);
        return;
    }
    if ctx.o.decompress || ctx.o.test {
        match engine::decompress(&input, ctx.o.fmt, &ctx.crc, ctx.o.threads, ctx.o.max_out) {
            Ok(d) => {
                if d.garbage == 1 {
                    ctx.warn("stdin: decompression OK, trailing garbage ignored");
                }
                if !ctx.o.test {
                    if let Err(e) = write_stdout(&d.data[..d.len]) {
                        ctx.fail(&format!("stdout: {}", e));
                    }
                }
            }
            Err(e) => ctx.fail(&format!("stdin: {}", dec_message(&e))),
        }
        return;
    }
    if !ctx.o.force && std::io::stdout().is_terminal() {
        ctx.fail("compressed data not written to a terminal. Use -f to force compression.\nFor help, type: gz -h");
        return;
    }
    let p = params(&ctx.o, 0, None);
    let out = engine::compress(&input, ctx.o.fmt, &p, &ctx.crc);
    if let Err(e) = write_stdout(&out) {
        ctx.fail(&format!("stdout: {}", e));
    }
}

fn list_one(ctx: &mut Ctx, shown: &str, input: &[u8], name: &str, csize: u64) {
    let _ = name;
    if input.len() < 18 || input[0] != 0x1f || input[1] != 0x8b {
        ctx.fail(&format!("{}: not in gzip format", shown));
        return;
    }
    let n = input.len();
    let crc = u32::from_le_bytes([input[n - 8], input[n - 7], input[n - 6], input[n - 5]]);
    let usize32 = u32::from_le_bytes([input[n - 4], input[n - 3], input[n - 2], input[n - 1]]) as u64;
    let hdr = match gzip::parse_header(input, &ctx.crc) {
        Ok(h) => h.len as u64,
        Err(_) => 10,
    };
    // gzip's ratio leaves the header and trailer out of the compressed size
    let body = if csize > hdr + 8 { csize - hdr - 8 } else { 0 };
    let uname = match strip_suffix(&ctx.o, shown) {
        Some(s) => s,
        None => shown.to_string(),
    };
    ctx.listed += 1;
    ctx.total_c += csize;
    ctx.total_u += usize32;
    if ctx.o.verbose {
        println!("{:>6} {:08x} {:>19} {:>19} {:>6} {}", "defla", crc, csize, usize32, percent(usize32, body), uname);
    } else {
        println!("{:>19} {:>19} {:>6} {}", csize, usize32, percent(usize32, body), uname);
    }
}

fn print_list_header(o: &Opts) {
    if o.verbose {
        println!("method crc      {:>19} {:>19}  ratio uncompressed_name", "compressed", "uncompressed");
    } else {
        println!("{:>19} {:>19}  ratio uncompressed_name", "compressed", "uncompressed");
    }
}

fn write_file(path: &str, data: &[u8], force: bool) -> Result<std::fs::File, std::io::Error> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true);
    if force {
        opts.create(true).truncate(true);
    } else {
        opts.create_new(true);
    }
    let mut f = opts.open(path)?;
    f.write_all(data)?;
    Ok(f)
}

fn file(ctx: &mut Ctx, path: &str) {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) => {
            ctx.fail(&format!("{}: {}", path, e));
            return;
        }
    };
    if meta.is_dir() {
        if ctx.o.recursive {
            dir(ctx, path);
        } else {
            ctx.warn(&format!("{} is a directory -- ignored", path));
        }
        return;
    }
    if !meta.is_file() && !(ctx.o.to_stdout || ctx.o.force) {
        ctx.warn(&format!("{} is not a regular file -- ignored", path));
        return;
    }
    let decompressing = ctx.o.decompress || ctx.o.test;
    let suffix = suffix_of(&ctx.o);
    // names
    let mut out_path = String::new();
    if !ctx.o.list && !ctx.o.test && !ctx.o.to_stdout {
        if decompressing {
            match strip_suffix(&ctx.o, path) {
                Some(s) => out_path = s,
                None => {
                    ctx.warn(&format!("{}: unknown suffix -- ignored", path));
                    return;
                }
            }
        } else {
            if path.ends_with(suffix.as_str()) && !ctx.o.force {
                ctx.warn(&format!("{} already has {} suffix -- unchanged", path, suffix));
                return;
            }
            out_path = format!("{}{}", path, suffix);
        }
        if !ctx.o.force && std::fs::metadata(&out_path).is_ok() {
            ctx.warn(&format!("{} already exists; not overwritten", out_path));
            return;
        }
    }
    let input = match std::fs::read(path) {
        Ok(v) => v,
        Err(e) => {
            ctx.fail(&format!("{}: {}", path, e));
            return;
        }
    };
    if ctx.o.list {
        list_one(ctx, path, &input, path, input.len() as u64);
        return;
    }
    let mut result: Vec<u8>;
    let mut mtime = mtime_of(&meta);
    if decompressing {
        let d = match engine::decompress(&input, ctx.o.fmt, &ctx.crc, ctx.o.threads, ctx.o.max_out) {
            Ok(d) => d,
            Err(e) => {
                ctx.fail(&format!("{}: {}", path, dec_message(&e)));
                return;
            }
        };
        if d.garbage == 1 {
            ctx.warn(&format!("{}: decompression OK, trailing garbage ignored", path));
        }
        if ctx.o.test {
            if ctx.o.verbose {
                eprintln!("{}:\t OK", path);
            }
            return;
        }
        if ctx.o.restore_name && !ctx.o.no_name {
            if d.mtime != 0 {
                mtime = d.mtime;
            }
            if let Some(n) = &d.name {
                let s = String::from_utf8_lossy(n).to_string();
                let b = base_name(&s);
                if !b.is_empty() && b != "." && b != ".." && !ctx.o.to_stdout {
                    let dirpart = match path.rfind('/') {
                        Some(i) => &path[..i + 1],
                        None => "",
                    };
                    out_path = format!("{}{}", dirpart, b);
                    if !ctx.o.force && std::fs::metadata(&out_path).is_ok() {
                        ctx.warn(&format!("{} already exists; not overwritten", out_path));
                        return;
                    }
                }
            }
        }
        let mut data = d.data;
        data.truncate(d.len);
        result = data;
    } else {
        let name_owned = base_name(path).as_bytes().to_vec();
        let name = if ctx.o.no_name || ctx.o.fmt != Format::Gzip { None } else { Some(&name_owned[..]) };
        let t = if ctx.o.no_name { 0 } else { mtime };
        let p = params(&ctx.o, t, name);
        result = engine::compress(&input, ctx.o.fmt, &p, &ctx.crc);
    }
    if ctx.o.to_stdout {
        if !decompressing && !ctx.o.force && std::io::stdout().is_terminal() {
            ctx.fail("compressed data not written to a terminal. Use -f to force compression.\nFor help, type: gz -h");
            return;
        }
        if let Err(e) = write_stdout(&result) {
            ctx.fail(&format!("stdout: {}", e));
        }
        return;
    }
    match write_file(&out_path, &result, ctx.o.force) {
        Ok(f) => {
            let _ = f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(mtime as u64));
            drop(f);
            let _ = std::fs::set_permissions(&out_path, meta.permissions());
        }
        Err(e) => {
            let _ = std::fs::remove_file(&out_path);
            ctx.fail(&format!("{}: {}", out_path, e));
            return;
        }
    }
    if ctx.o.verbose {
        let (a, b) = if decompressing { (input.len() as u64, result.len() as u64) } else { (result.len() as u64, input.len() as u64) };
        let r = if decompressing { percent(b, a) } else { percent(b, a) };
        eprintln!("{}:\t{:>6} -- replaced with {}", path, r, out_path);
    }
    if !ctx.o.keep {
        if let Err(e) = std::fs::remove_file(path) {
            ctx.warn(&format!("{}: {}", path, e));
        }
    }
    result.clear();
}

fn dir(ctx: &mut Ctx, path: &str) {
    let rd = match std::fs::read_dir(path) {
        Ok(r) => r,
        Err(e) => {
            ctx.fail(&format!("{}: {}", path, e));
            return;
        }
    };
    let mut names: Vec<String> = Vec::new();
    for entry in rd {
        if let Ok(e) = entry {
            names.push(e.file_name().to_string_lossy().to_string());
        }
    }
    names.sort();
    for n in names {
        let child = if path.ends_with('/') { format!("{}{}", path, n) } else { format!("{}/{}", path, n) };
        match std::fs::symlink_metadata(&child) {
            Ok(m) => {
                if m.is_dir() || m.is_file() {
                    file(ctx, &child);
                }
            }
            Err(_) => {}
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    std::process::exit(run(args));
}

fn run(args: Vec<String>) -> i32 {
    let o = match parse(args) {
        Ok(o) => o,
        Err(code) => return code,
    };
    let mut ctx = Ctx { o, crc: Crc::new(), status: 0, listed: 0, total_c: 0, total_u: 0 };
    let files = ctx.o.files.clone();
    if ctx.o.list {
        print_list_header(&ctx.o);
    }
    if files.is_empty() {
        stream(&mut ctx);
    } else {
        for f in files {
            if f == "-" {
                stream(&mut ctx);
            } else {
                file(&mut ctx, &f);
            }
        }
    }
    if ctx.o.list && ctx.listed > 1 {
        let ratio = percent(ctx.total_u, ctx.total_c);
        if ctx.o.verbose {
            println!("{:>6} {:>8} {:>19} {:>19} {:>6} (totals)", "", "", ctx.total_c, ctx.total_u, ratio);
        } else {
            println!("{:>19} {:>19} {:>6} (totals)", ctx.total_c, ctx.total_u, ratio);
        }
    }
    ctx.status
}
