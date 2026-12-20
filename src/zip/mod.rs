// A zip reader driven by the central directory (stored and deflate entries, zip64, data descriptors).
// Sizes come from the central directory; the local header is only used to find the data and must agree on the name.
// Archives whose entries overlap each other (the "zip quine" and overlapping-file bombs) are refused whole.
use crate::inflate::Inflater;
use crate::unpack::{Entry, Extractor, Kind, Verdict};
use crate::xz::check::Crc32Tab;
use crate::xz::{Input, Sink, XzError};
use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;

#[derive(Clone)]
pub enum Src { Mem(Arc<Vec<u8>>), Path(String) }

impl Src {
    fn read_at(&self, off: u64, n: usize) -> Result<Vec<u8>, XzError> {
        match self {
            Src::Mem(v) => {
                let end = off.checked_add(n as u64).ok_or(XzError::Truncated)?;
                if end > v.len() as u64 { return Err(XzError::Truncated); }
                Ok(v[off as usize..end as usize].to_vec())
            }
            Src::Path(p) => {
                let mut f = std::fs::File::open(p).map_err(|_| XzError::Truncated)?;
                f.seek(SeekFrom::Start(off)).map_err(|_| XzError::Truncated)?;
                let mut b = vec![0u8; n];
                f.read_exact(&mut b).map_err(|_| XzError::Truncated)?;
                Ok(b)
            }
        }
    }
}

struct RangeReader { src: Src, f: Option<std::fs::File>, pos: u64, end: u64 }

impl Read for RangeReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.end { return Ok(0); }
        let want = if ((self.end - self.pos) as u128) < buf.len() as u128 { (self.end - self.pos) as usize } else { buf.len() };
        match &self.src {
            Src::Mem(v) => {
                let s = self.pos as usize;
                if s + want > v.len() { return Ok(0); }
                buf[..want].copy_from_slice(&v[s..s + want]);
            }
            Src::Path(p) => {
                if self.f.is_none() { self.f = Some(std::fs::File::open(p)?); }
                if let Some(f) = &mut self.f {
                    f.seek(SeekFrom::Start(self.pos))?;
                    let k = f.read(&mut buf[..want])?;
                    self.pos += k as u64;
                    return Ok(k);
                }
            }
        }
        self.pos += want as u64;
        Ok(want)
    }
}

fn u16le(b: &[u8], o: usize) -> u32 { u16::from_le_bytes([b[o], b[o + 1]]) as u32 }
fn u32le(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }
fn u64le(b: &[u8], o: usize) -> u64 { u64::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3], b[o + 4], b[o + 5], b[o + 6], b[o + 7]]) }

struct ZEntry {
    name: Vec<u8>,
    flags: u32,
    method: u32,
    crc: u32,
    csize: u64,
    usize_: u64,
    lho: u64,
    mode: u32,
    is_dir_attr: bool,
    unix: bool,
    data_start: u64,
    mtime: i64,
}

fn dos_time(d: u32, t: u32) -> i64 {
    // approximate: days from 1980, enough for file times
    let year = 1980 + (d >> 9) as i64;
    let month = ((d >> 5) & 15) as i64;
    let day = (d & 31) as i64;
    if month == 0 || month > 12 || day == 0 { return 0; }
    let (y, m) = if month <= 2 { (year - 1, month + 9) } else { (year, month - 3) };
    let era = y / 400;
    let yoe = y - era * 400;
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    days * 86400 + ((t >> 11) as i64) * 3600 + (((t >> 5) & 63) as i64) * 60 + ((t & 31) as i64) * 2
}

struct EntrySink<'a> { ex: &'a mut Extractor, crc: &'a Crc32Tab, c: u32, n: u64, limit: u64, link: Option<Vec<u8>> }

impl<'a> Sink for EntrySink<'a> {
    fn write(&mut self, d: &[u8]) -> Result<(), XzError> {
        self.n += d.len() as u64;
        if self.n > self.limit { return Err(XzError::Corrupt("size-mismatch")); }
        self.c = self.crc.update(self.c, d);
        match &mut self.link {
            Some(l) => { l.extend_from_slice(d); Ok(()) }
            None => self.ex.data(d),
        }
    }
}

/// Reads the data of one entry (stored or deflate) into `sink`. Returns the CRC-32 and the byte count.
fn read_entry(src: &Src, z: &ZEntry, inf: &mut Inflater, sink: &mut dyn Sink) -> Result<(), XzError> {
    let rr = RangeReader { src: src.clone(), f: None, pos: z.data_start, end: z.data_start + z.csize };
    let mut inp = Input::from_reader(Box::new(rr));
    if z.method == 0 {
        if z.csize != z.usize_ { return Err(XzError::Corrupt("size-mismatch")); }
        loop {
            let n = inp.fill(1 << 16);
            if n == 0 { break; }
            sink.write(inp.data())?;
            inp.consume(n);
        }
        Ok(())
    } else {
        inf.run(&mut inp, sink)
    }
}

pub fn extract_zip(src: Src, len: u64, ex: &mut Extractor) -> Result<(), XzError> {
    ex.fixed_in = len;
    if len < 22 { return Err(XzError::Format); }
    let tail_n = if len < 65535 + 22 + 20 { len as usize } else { 65535 + 22 + 20 };
    let tail_off = len - tail_n as u64;
    let tail = src.read_at(tail_off, tail_n)?;
    // the end of central directory record
    let mut eocd = None;
    let mut i = tail.len() as i64 - 22;
    while i >= 0 {
        let p = i as usize;
        if tail[p..p + 4] == [0x50, 0x4b, 5, 6] {
            let cl = u16le(&tail, p + 20) as usize;
            if p + 22 + cl == tail.len() { eocd = Some(p); break; }
        }
        i -= 1;
    }
    let p = match eocd { Some(p) => p, None => return Err(XzError::Format) };
    let mut entries = u16le(&tail, p + 10) as u64;
    let mut cd_size = u32le(&tail, p + 12) as u64;
    let mut cd_off = u32le(&tail, p + 16) as u64;
    if (entries == 0xffff || cd_size == 0xffffffff || cd_off == 0xffffffff) && p >= 20 && tail[p - 20..p - 16] == [0x50, 0x4b, 6, 7] {
        let z64off = u64le(&tail, p - 20 + 8);
        let r = src.read_at(z64off, 56)?;
        if r[..4] != [0x50, 0x4b, 6, 6] { return Err(XzError::Corrupt("zip64 end record")); }
        entries = u64le(&r, 32);
        cd_size = u64le(&r, 40);
        cd_off = u64le(&r, 48);
    }
    if cd_off.checked_add(cd_size).map(|e| e > len).unwrap_or(true) { return Err(XzError::Corrupt("central directory is outside the file")); }
    if entries > cd_size / 46 + 1 { return Err(XzError::Corrupt("more entries than the central directory can hold")); }
    if entries > ex.lim.max_entries { return Err(ex.abort("too-many-entries", &format!("{} entries declared, more than {}", entries, ex.lim.max_entries))); }
    if cd_size > (1u64 << 31) { return Err(XzError::Corrupt("central directory is too large")); }
    let cd = src.read_at(cd_off, cd_size as usize)?;
    let mut list: Vec<ZEntry> = Vec::new();
    let mut pos = 0usize;
    for _ in 0..entries {
        if pos + 46 > cd.len() || cd[pos..pos + 4] != [0x50, 0x4b, 1, 2] { return Err(XzError::Corrupt("central directory entry")); }
        let made = u16le(&cd, pos + 4);
        let flags = u16le(&cd, pos + 8);
        let method = u16le(&cd, pos + 10);
        let mt = u16le(&cd, pos + 12);
        let md = u16le(&cd, pos + 14);
        let crc = u32le(&cd, pos + 16);
        let mut csize = u32le(&cd, pos + 20) as u64;
        let mut usize_ = u32le(&cd, pos + 24) as u64;
        let nl = u16le(&cd, pos + 28) as usize;
        let el = u16le(&cd, pos + 30) as usize;
        let cl = u16le(&cd, pos + 32) as usize;
        let ext_attr = u32le(&cd, pos + 38);
        let mut lho = u32le(&cd, pos + 42) as u64;
        if pos + 46 + nl + el + cl > cd.len() { return Err(XzError::Corrupt("central directory entry")); }
        let name = cd[pos + 46..pos + 46 + nl].to_vec();
        let extra = &cd[pos + 46 + nl..pos + 46 + nl + el];
        let mut e = 0usize;
        while e + 4 <= extra.len() {
            let id = u16le(extra, e);
            let sz = u16le(extra, e + 2) as usize;
            if e + 4 + sz > extra.len() { break; }
            if id == 1 {
                let mut o = e + 4;
                if usize_ == 0xffffffff { if o + 8 > e + 4 + sz { return Err(XzError::Corrupt("zip64 extra field")); } usize_ = u64le(extra, o); o += 8; }
                if csize == 0xffffffff { if o + 8 > e + 4 + sz { return Err(XzError::Corrupt("zip64 extra field")); } csize = u64le(extra, o); o += 8; }
                if lho == 0xffffffff { if o + 8 > e + 4 + sz { return Err(XzError::Corrupt("zip64 extra field")); } lho = u64le(extra, o); }
            }
            e += 4 + sz;
        }
        let unix = (made >> 8) == 3;
        list.push(ZEntry { name, flags, method, crc, csize, usize_, lho, mode: ext_attr >> 16, is_dir_attr: ext_attr & 0x10 != 0, unix, data_start: 0, mtime: dos_time(md, mt) });
        pos += 46 + nl + el + cl;
    }
    // where each entry's data starts, and whether any two entries overlap
    let mut ranges: Vec<(u64, u64)> = Vec::new();
    for z in list.iter_mut() {
        let lh = match src.read_at(z.lho, 30) { Ok(b) => b, Err(_) => continue };
        if lh[..4] != [0x50, 0x4b, 3, 4] { continue; }
        let n = u16le(&lh, 26) as u64;
        let m = u16le(&lh, 28) as u64;
        z.data_start = z.lho + 30 + n + m;
        ranges.push((z.lho, z.data_start + z.csize));
    }
    ranges.sort();
    for w in ranges.windows(2) {
        if w[1].0 < w[0].1 { return Err(ex.abort("overlapping-entries", "entries share bytes of the archive (a zip bomb technique)")); }
    }
    let crc = Crc32Tab::new();
    let mut inf = Inflater::new();
    for z in list.iter() {
        let shown = String::from_utf8_lossy(&z.name).to_string();
        let is_dir = (z.unix && (z.mode & 0o170000) == 0o040000) || z.is_dir_attr || z.name.last() == Some(&b'/') || z.name.last() == Some(&b'\\');
        let kind = if z.unix {
            match z.mode & 0o170000 {
                0o120000 => Kind::Symlink,
                0o040000 => Kind::Dir,
                0o100000 | 0 => if is_dir { Kind::Dir } else { Kind::File },
                0o020000 | 0o060000 => Kind::Device,
                0o010000 => Kind::Fifo,
                _ => Kind::Other,
            }
        } else if is_dir { Kind::Dir } else { Kind::File };
        if z.flags & 0x41 != 0 { ex.refuse_external(&z.name, kind, "encrypted", "encrypted entries are not supported")?; continue; }
        if z.method != 0 && z.method != 8 && kind != Kind::Dir { ex.refuse_external(&z.name, kind, "unsupported-method", &format!("compression method {}", z.method))?; continue; }
        let mode = if z.unix && z.mode & 0o7777 != 0 { z.mode & 0o7777 } else if kind == Kind::Dir { 0o755 } else { 0o644 };
        // the local header must name the same file
        if kind != Kind::Dir {
            if z.data_start == 0 { ex.refuse_external(&z.name, kind, "local-header-mismatch", "no valid local header at the recorded offset")?; continue; }
            let lh = src.read_at(z.lho, 30 + z.name.len()).ok();
            let ok = match &lh { Some(b) => b[26..28] == (z.name.len() as u16).to_le_bytes() && b[30..] == z.name[..], None => false };
            if !ok { ex.refuse_external(&z.name, kind, "local-header-mismatch", "the local header names a different file")?; continue; }
            if z.csize > len || z.data_start + z.csize > len { ex.refuse_external(&z.name, kind, "size-mismatch", "the data runs past the end of the archive")?; continue; }
        }
        if kind == Kind::Symlink {
            if z.usize_ > 4096 { ex.refuse_external(&z.name, kind, "bad-name", "link target is longer than 4096 bytes")?; continue; }
            let mut es = EntrySink { ex: &mut *ex, crc: &crc, c: 0, n: 0, limit: z.usize_, link: Some(Vec::new()) };
            let r = read_entry(&src, z, &mut inf, &mut es);
            let (c, n, link) = (es.c, es.n, es.link.take().unwrap_or_default());
            if r.is_err() || n != z.usize_ || c != z.crc { ex.refuse_external(&z.name, kind, "crc-mismatch", "the link target does not decode cleanly")?; continue; }
            let e = Entry { name: z.name.clone(), kind, mode, size: 0, link, mtime: z.mtime, backslash_is_sep: true };
            ex.begin(&e)?;
            continue;
        }
        let e = Entry { name: z.name.clone(), kind, mode, size: if kind == Kind::File { z.usize_ } else { 0 }, link: Vec::new(), mtime: z.mtime, backslash_is_sep: true };
        if kind == Kind::File && z.csize > 0 && ex.lim.max_ratio > 0 && z.usize_ > (1 << 20) && z.usize_ / z.csize > ex.lim.max_ratio {
            ex.refuse_external(&z.name, kind, "ratio-limit", &format!("{} bytes from {} compressed bytes", z.usize_, z.csize))?;
            continue;
        }
        match ex.begin(&e)? {
            Verdict::Skip => {}
            Verdict::Data => {
                let mut es = EntrySink { ex: &mut *ex, crc: &crc, c: 0, n: 0, limit: z.usize_, link: None };
                let r = if z.usize_ == 0 && z.csize == 0 { Ok(()) } else { read_entry(&src, z, &mut inf, &mut es) };
                let (c, n) = (es.c, es.n);
                match r {
                    Err(XzError::Sink) => return Err(XzError::Sink),
                    Err(XzError::OutputLimit) => return Err(XzError::OutputLimit),
                    Err(_) => ex.fail_current(&shown, "size-mismatch", "the entry does not decode to the declared size")?,
                    Ok(()) => {
                        if n != z.usize_ { ex.fail_current(&shown, "size-mismatch", "the entry decodes to fewer bytes than declared")?; }
                        else if c != z.crc { ex.fail_current(&shown, "crc-mismatch", "CRC-32 differs from the central directory")?; }
                        else { ex.end()?; }
                    }
                }
            }
        }
    }
    Ok(())
}
