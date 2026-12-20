// The safe extractor: one policy for every archive format. A format reader (tar, zip) turns its records into
// `Entry` values and feeds the bytes of regular files; the `Extractor` decides what may touch the disk.
//
// What it refuses or neutralises, by reason code (see docs/POLICY.md):
//   absolute-path, path-traversal, bad-name, non-utf8-name, name-too-long, too-deep   names that escape or cannot be handled
//   duplicate, parent-not-directory, write-through-symlink, exists                   collisions and tricks with earlier entries
//   symlink-absolute, symlink-escape, symlink-loop, symlinks-disabled, hardlink-target   links that point outside or at the wrong thing
//   special-file, unsupported-type                                                    devices, fifos, sockets, sparse files
//   file-size-limit, total-size-limit, too-many-entries, ratio-limit                  bombs (the last three stop the whole extraction)
//   encrypted, unsupported-method, size-mismatch, crc-mismatch, local-header-mismatch, overlapping-entries   zip problems
// Neutralised (extracted, but changed): setuid-stripped, setgid-stripped, sticky-stripped.
pub mod json;
pub mod cli;

use crate::xz::XzError;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind { File, Dir, Symlink, Hardlink, Device, Fifo, Other }

impl Kind {
    pub fn name(&self) -> &'static str {
        match self { Kind::File => "file", Kind::Dir => "dir", Kind::Symlink => "symlink", Kind::Hardlink => "hardlink", Kind::Device => "device", Kind::Fifo => "fifo", Kind::Other => "other" }
    }
}

pub struct Entry {
    pub name: Vec<u8>,
    pub kind: Kind,
    pub mode: u32,
    pub size: u64,
    pub link: Vec<u8>,
    pub mtime: i64,
    pub backslash_is_sep: bool, // zip names written on Windows
}

pub struct Limits {
    pub max_entries: u64,
    pub max_total: u64,
    pub max_file: u64,
    pub max_ratio: u64,   // 0 = no ratio limit
    pub max_depth: usize,
    pub allow_symlinks: bool,
}

impl Limits {
    pub fn default() -> Limits {
        Limits { max_entries: 1_000_000, max_total: 16 << 30, max_file: 16 << 30, max_ratio: 1000, max_depth: 128, allow_symlinks: true }
    }
}

const RATIO_FLOOR: u64 = 64 << 20; // the ratio is only judged once this much has been written

pub struct Record {
    pub name: String,
    pub kind: &'static str,
    pub action: &'static str, // "refused" or "neutralised"
    pub reason: &'static str,
    pub detail: String,
}

pub struct Report {
    pub entries: u64,
    pub extracted: u64,
    pub refused: u64,
    pub neutralised: u64,
    pub bytes: u64,
    pub records: Vec<Record>,
    pub aborted: Option<(&'static str, String)>,
}

enum Node { Dir, File, Symlink(String) }

struct Cur {
    file: Option<std::fs::File>,
    path: String,
    mtime: i64,
    left: u64,
}

pub struct Extractor {
    root: String,
    pub dry: bool,
    pub lim: Limits,
    pub strict: bool,
    pub overwrite: bool,
    pub strip: usize,
    pub quiet_list: bool,
    tree: HashMap<String, Node>,
    real_dirs: HashSet<String>,
    dir_modes: Vec<(String, u32, i64)>,
    cur: Option<Cur>,
    pub rep: Report,
    pub in_bytes: Arc<AtomicU64>,
    pub fixed_in: u64, // for archives read at random (zip): the size of the archive
}

pub enum Verdict { Skip, Data }

fn is_ctl(c: u8) -> bool { c < 0x20 || c == 0x7f }

impl Extractor {
    pub fn new(root: &str, dry: bool, lim: Limits) -> Extractor {
        Extractor {
            root: root.trim_end_matches('/').to_string(), dry, lim, strict: false, overwrite: false, strip: 0, quiet_list: true,
            tree: HashMap::new(), real_dirs: HashSet::new(), dir_modes: Vec::new(), cur: None,
            rep: Report { entries: 0, extracted: 0, refused: 0, neutralised: 0, bytes: 0, records: Vec::new(), aborted: None },
            in_bytes: Arc::new(AtomicU64::new(0)), fixed_in: 0,
        }
    }

    fn refuse(&mut self, e: &Entry, shown: &str, reason: &'static str, detail: &str) -> Result<Verdict, XzError> {
        self.rep.refused += 1;
        if self.rep.records.len() < 10000 {
            self.rep.records.push(Record { name: shown.to_string(), kind: e.kind.name(), action: "refused", reason, detail: detail.to_string() });
        }
        if self.strict { self.rep.aborted = Some((reason, format!("strict mode: {}", shown))); return Err(XzError::Sink); }
        Ok(Verdict::Skip)
    }

    fn neutralise(&mut self, name: &str, kind: &'static str, reason: &'static str, detail: &str) {
        self.rep.neutralised += 1;
        if self.rep.records.len() < 10000 {
            self.rep.records.push(Record { name: name.to_string(), kind, action: "neutralised", reason, detail: detail.to_string() });
        }
    }

    pub fn abort(&mut self, reason: &'static str, detail: &str) -> XzError {
        if self.rep.aborted.is_none() { self.rep.aborted = Some((reason, detail.to_string())); }
        XzError::Sink
    }

    /// Splits and checks a name. Returns the components, or a reason code.
    fn clean(&self, raw: &[u8], backslash: bool) -> Result<Vec<String>, (&'static str, String)> {
        let s = match std::str::from_utf8(raw) { Ok(s) => s.to_string(), Err(_) => return Err(("non-utf8-name", String::from_utf8_lossy(raw).to_string())) };
        let shown = s.clone();
        if s.as_bytes().iter().any(|b| *b == 0) { return Err(("bad-name", "contains NUL".to_string())); }
        let s = if backslash { s.replace('\\', "/") } else { s };
        if s.starts_with('/') { return Err(("absolute-path", shown)); }
        let b = s.as_bytes();
        if b.len() >= 2 && b[1] == b':' && (b[0] as char).is_ascii_alphabetic() { return Err(("absolute-path", shown)); }
        if b.len() > 4096 { return Err(("name-too-long", "more than 4096 bytes".to_string())); }
        let mut out: Vec<String> = Vec::new();
        for c in s.split('/') {
            if c.is_empty() || c == "." { continue; }
            if c == ".." { return Err(("path-traversal", shown)); }
            if c.len() > 255 { return Err(("name-too-long", "a component is longer than 255 bytes".to_string())); }
            if c.as_bytes().iter().any(|x| is_ctl(*x)) { return Err(("bad-name", "control character in name".to_string())); }
            out.push(c.to_string());
        }
        if out.len() > self.lim.max_depth { return Err(("too-deep", format!("{} components", out.len()))); }
        Ok(out)
    }

    /// Walks `target` from the directory `start`, following the symbolic links this archive has made, and says
    /// whether it stays inside the root. Returns the resolved components.
    fn resolve(&self, start: &[String], target: &str) -> Result<Vec<String>, &'static str> {
        let mut stack: Vec<String> = start.to_vec();
        let mut pending: Vec<String> = target.split('/').rev().map(|x| x.to_string()).collect();
        let mut hops = 0u32;
        while let Some(c) = pending.pop() {
            if c.is_empty() || c == "." { continue; }
            if c == ".." { if stack.is_empty() { return Err("symlink-escape"); } stack.pop(); continue; }
            stack.push(c);
            let key = stack.join("/");
            if let Some(Node::Symlink(t)) = self.tree.get(&key) {
                hops += 1;
                if hops > 40 { return Err("symlink-loop"); }
                if t.starts_with('/') { return Err("symlink-absolute"); }
                stack.pop();
                for p in t.split('/').rev() { pending.push(p.to_string()); }
            }
        }
        Ok(stack)
    }

    fn check_parents(&self, comps: &[String]) -> Result<(), &'static str> {
        let mut key = String::new();
        for i in 0..comps.len().saturating_sub(1) {
            if i > 0 { key.push('/'); }
            key.push_str(&comps[i]);
            match self.tree.get(&key) {
                Some(Node::Symlink(_)) => return Err("write-through-symlink"),
                Some(Node::File) => return Err("parent-not-directory"),
                _ => {}
            }
        }
        Ok(())
    }

    fn real(&self, comps: &[String]) -> String {
        if comps.is_empty() { return self.root.clone(); }
        format!("{}/{}", self.root, comps.join("/"))
    }

    /// Makes sure every directory above `comps` (and `comps` itself if `self_too`) is a real directory.
    fn make_dirs(&mut self, comps: &[String], self_too: bool) -> Result<(), &'static str> {
        let upto = if self_too { comps.len() } else { comps.len().saturating_sub(1) };
        for i in 1..=upto {
            let key = comps[..i].join("/");
            if self.real_dirs.contains(&key) { continue; }
            if !self.tree.contains_key(&key) { self.tree.insert(key.clone(), Node::Dir); }
            if !self.dry {
                let p = format!("{}/{}", self.root, key);
                match std::fs::symlink_metadata(&p) {
                    Ok(m) => {
                        if m.file_type().is_symlink() { return Err("write-through-symlink"); }
                        if !m.is_dir() { return Err("parent-not-directory"); }
                    }
                    Err(_) => { if std::fs::create_dir(&p).is_err() { return Err("parent-not-directory"); } }
                }
            }
            self.real_dirs.insert(key);
        }
        Ok(())
    }

    fn tally_input(&self) -> u64 {
        if self.fixed_in > 0 { self.fixed_in } else { self.in_bytes.load(Ordering::Relaxed) }
    }

    /// Starts one entry. `Verdict::Data` means the caller must now feed exactly `e.size` bytes with `data`, then call `end`.
    pub fn begin(&mut self, e: &Entry) -> Result<Verdict, XzError> {
        self.rep.entries += 1;
        if self.rep.entries > self.lim.max_entries { return Err(self.abort("too-many-entries", &format!("more than {} entries", self.lim.max_entries))); }
        let shown = String::from_utf8_lossy(&e.name).to_string();
        let mut comps = match self.clean(&e.name, e.backslash_is_sep) {
            Ok(c) => c,
            Err((r, d)) => return self.refuse(e, &shown, r, &d),
        };
        if self.strip > 0 {
            if comps.len() <= self.strip { return Ok(Verdict::Skip); }
            comps.drain(..self.strip);
        }
        if comps.is_empty() { return Ok(Verdict::Skip); } // the archive root itself
        let key = comps.join("/");
        if let Err(r) = self.check_parents(&comps) { return self.refuse(e, &shown, r, "an earlier entry occupies the path above"); }
        match e.kind {
            Kind::Device | Kind::Fifo | Kind::Other => return self.refuse(e, &shown, "special-file", "devices, pipes and sockets are never extracted"),
            _ => {}
        }
        let mode_in = e.mode & 0o7777;
        let mut mode = mode_in & 0o777;
        if mode_in & 0o4000 != 0 { self.neutralise(&shown, e.kind.name(), "setuid-stripped", "the setuid bit was removed"); }
        if mode_in & 0o2000 != 0 { self.neutralise(&shown, e.kind.name(), "setgid-stripped", "the setgid bit was removed"); }
        if mode_in & 0o1000 != 0 { self.neutralise(&shown, e.kind.name(), "sticky-stripped", "the sticky bit was removed"); }
        match e.kind {
            Kind::Dir => {
                match self.tree.get(&key) {
                    Some(Node::Dir) | None => {}
                    _ => return self.refuse(e, &shown, "duplicate", "a non-directory with this name was already extracted"),
                }
                if let Err(r) = self.make_dirs(&comps, true) { return self.refuse(e, &shown, r, "cannot create the directory"); }
                mode |= 0o700;
                if !self.dry { self.dir_modes.push((key, mode, e.mtime)); }
                self.rep.extracted += 1;
                Ok(Verdict::Skip)
            }
            Kind::File => {
                if self.tree.contains_key(&key) { return self.refuse(e, &shown, "duplicate", "an entry with this name was already extracted"); }
                if e.size > self.lim.max_file { return self.refuse(e, &shown, "file-size-limit", &format!("{} bytes is more than the {} allowed", e.size, self.lim.max_file)); }
                if let Err(r) = self.make_dirs(&comps, false) { return self.refuse(e, &shown, r, "cannot create the directory above"); }
                let path = self.real(&comps);
                let mut file = None;
                if !self.dry {
                    if self.overwrite {
                        if let Ok(m) = std::fs::symlink_metadata(&path) { if !m.is_dir() { let _ = std::fs::remove_file(&path); } }
                    }
                    match std::fs::OpenOptions::new().write(true).create_new(true).mode(mode | 0o600).open(&path) {
                        Ok(f) => file = Some(f),
                        Err(_) => return self.refuse(e, &shown, "exists", "the target path already exists or cannot be created"),
                    }
                }
                self.tree.insert(key, Node::File);
                self.cur = Some(Cur { file, path, mtime: e.mtime, left: e.size });
                self.rep.extracted += 1;
                Ok(Verdict::Data)
            }
            Kind::Symlink => {
                if !self.lim.allow_symlinks { return self.refuse(e, &shown, "symlinks-disabled", "--no-symlinks is set"); }
                if self.tree.contains_key(&key) { return self.refuse(e, &shown, "duplicate", "an entry with this name was already extracted"); }
                let target = match std::str::from_utf8(&e.link) { Ok(t) => t.to_string(), Err(_) => return self.refuse(e, &shown, "non-utf8-name", "link target is not UTF-8") };
                if target.is_empty() || target.as_bytes().iter().any(|b| *b == 0) { return self.refuse(e, &shown, "bad-name", "empty or invalid link target"); }
                if target.starts_with('/') { return self.refuse(e, &shown, "symlink-absolute", &format!("-> {}", target)); }
                let dir: Vec<String> = comps[..comps.len() - 1].to_vec();
                if let Err(r) = self.resolve(&dir, &target) { return self.refuse(e, &shown, r, &format!("-> {}", target)); }
                if let Err(r) = self.make_dirs(&comps, false) { return self.refuse(e, &shown, r, "cannot create the directory above"); }
                if !self.dry {
                    let path = self.real(&comps);
                    if self.overwrite { let _ = std::fs::remove_file(&path); }
                    if std::os::unix::fs::symlink(&target, &path).is_err() { return self.refuse(e, &shown, "exists", "the target path already exists or cannot be created"); }
                }
                self.tree.insert(key, Node::Symlink(target));
                self.rep.extracted += 1;
                Ok(Verdict::Skip)
            }
            Kind::Hardlink => {
                if self.tree.contains_key(&key) { return self.refuse(e, &shown, "duplicate", "an entry with this name was already extracted"); }
                let mut lc = match self.clean(&e.link, e.backslash_is_sep) { Ok(c) => c, Err((r, d)) => return self.refuse(e, &shown, if r == "path-traversal" || r == "absolute-path" { "hardlink-target" } else { r }, &d) };
                if self.strip > 0 { if lc.len() <= self.strip { return self.refuse(e, &shown, "hardlink-target", "target is outside the stripped tree"); } lc.drain(..self.strip); }
                if let Err(r) = self.check_parents(&lc) { return self.refuse(e, &shown, "hardlink-target", r); }
                match self.tree.get(&lc.join("/")) {
                    Some(Node::File) => {}
                    _ => return self.refuse(e, &shown, "hardlink-target", "the target is not a regular file extracted earlier from this archive"),
                }
                if let Err(r) = self.make_dirs(&comps, false) { return self.refuse(e, &shown, r, "cannot create the directory above"); }
                if !self.dry {
                    let path = self.real(&comps);
                    if self.overwrite { let _ = std::fs::remove_file(&path); }
                    if std::fs::hard_link(self.real(&lc), &path).is_err() { return self.refuse(e, &shown, "exists", "cannot create the hard link"); }
                }
                self.tree.insert(key, Node::File);
                self.rep.extracted += 1;
                Ok(Verdict::Skip)
            }
            _ => self.refuse(e, &shown, "unsupported-type", "unknown entry type"),
        }
    }

    /// Bytes of the current file.
    pub fn data(&mut self, d: &[u8]) -> Result<(), XzError> {
        let n = d.len() as u64;
        let over = match &self.cur { Some(c) => n > c.left, None => true };
        if over { return Err(self.abort("size-mismatch", "more data than the entry declares")); }
        self.rep.bytes += n;
        if self.rep.bytes > self.lim.max_total { return Err(self.abort("total-size-limit", &format!("more than {} bytes in all", self.lim.max_total))); }
        if self.lim.max_ratio > 0 && self.rep.bytes > RATIO_FLOOR {
            let inb = self.tally_input();
            if inb > 0 && self.rep.bytes / inb > self.lim.max_ratio {
                return Err(self.abort("ratio-limit", &format!("{} bytes out of {} bytes in is more than {}:1", self.rep.bytes, inb, self.lim.max_ratio)));
            }
        }
        let mut failed = false;
        if let Some(c) = &mut self.cur {
            c.left -= n;
            if let Some(f) = &mut c.file { if f.write_all(d).is_err() { failed = true; } }
        }
        if failed { return Err(self.abort("write-error", "cannot write to the output file")); }
        Ok(())
    }

    /// Ends the current file. `complete` is false when the data stopped short.
    pub fn end(&mut self) -> Result<(), XzError> {
        if let Some(c) = self.cur.take() {
            if c.left != 0 { return Err(self.abort("size-mismatch", "less data than the entry declares")); }
            if let Some(f) = c.file {
                if c.mtime > 0 { let _ = f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(c.mtime as u64)); }
            }
            let _ = c.path;
        }
        Ok(())
    }

    /// Drops the file being written (an entry that failed in the middle) and counts it as refused.
    pub fn fail_current(&mut self, name: &str, reason: &'static str, detail: &str) -> Result<(), XzError> {
        if let Some(c) = self.cur.take() {
            drop(c.file);
            if !self.dry { let _ = std::fs::remove_file(&c.path); }
            self.rep.extracted -= 1;
            self.rep.refused += 1;
            if self.rep.records.len() < 10000 {
                self.rep.records.push(Record { name: name.to_string(), kind: "file", action: "refused", reason, detail: detail.to_string() });
            }
            if self.strict { self.rep.aborted = Some((reason, format!("strict mode: {}", name))); return Err(XzError::Sink); }
        }
        Ok(())
    }

    /// Records an entry that a format reader refused before it reached `begin`.
    pub fn refuse_external(&mut self, name: &[u8], kind: Kind, reason: &'static str, detail: &str) -> Result<(), XzError> {
        self.rep.entries += 1;
        let e = Entry { name: name.to_vec(), kind, mode: 0, size: 0, link: Vec::new(), mtime: 0, backslash_is_sep: false };
        let shown = String::from_utf8_lossy(name).to_string();
        self.refuse(&e, &shown, reason, detail).map(|_| ())
    }

    /// Applies directory permissions and times last, so that read-only directories do not get in the way.
    pub fn finish(&mut self) {
        if self.dry { return; }
        let dirs = std::mem::take(&mut self.dir_modes);
        for (key, mode, mtime) in dirs.into_iter().rev() {
            let p = format!("{}/{}", self.root, key);
            let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode));
            if mtime > 0 {
                if let Ok(f) = std::fs::File::open(&p) { let _ = f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(mtime as u64)); }
            }
        }
    }
}
