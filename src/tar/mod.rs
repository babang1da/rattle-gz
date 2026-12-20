// A streaming tar reader (ustar, pax, GNU long names and links). It is a `Sink`: put the bytes of the tar
// stream in, and it calls the `Extractor` for every entry. It never trusts a name or a size: the extractor decides.
use crate::unpack::{Entry, Extractor, Kind, Verdict};
use crate::xz::{Sink, XzError};

const MAX_META: usize = 1 << 20; // longest pax or GNU long-name record accepted

enum St {
    Header,
    Data { left: u64, pad: usize, write: bool },
    Meta { left: u64, pad: usize, what: u8 }, // what: b'x' pax, b'g' global pax, b'L' long name, b'K' long link
    End,
}

pub struct TarReader<'a> {
    ex: &'a mut Extractor,
    st: St,
    hdr: Vec<u8>,
    meta: Vec<u8>,
    zero_blocks: u32,
    started: bool,
    long_name: Option<Vec<u8>>,
    long_link: Option<Vec<u8>>,
    pax: Vec<(String, Vec<u8>)>,
    cur_name: String,
    pub blocks: u64,
}

fn cstr(b: &[u8]) -> &[u8] {
    match b.iter().position(|x| *x == 0) { Some(i) => &b[..i], None => b }
}

/// Parses an octal field, or a GNU base-256 number when the top bit of the first byte is set.
fn num(b: &[u8]) -> Option<u64> {
    if b.is_empty() { return Some(0); }
    if b[0] & 0x80 != 0 {
        if b[0] & 0x40 != 0 { return None; } // negative
        let mut v = (b[0] & 0x3f) as u64;
        for x in &b[1..] {
            if v > (u64::MAX >> 8) { return None; }
            v = (v << 8) | *x as u64;
        }
        return Some(v);
    }
    let mut v = 0u64;
    let mut seen = false;
    for &c in b {
        if c == 0 || c == b' ' { if seen { break; } else { continue; } }
        if c < b'0' || c > b'7' { return None; }
        seen = true;
        if v > (u64::MAX >> 3) { return None; }
        v = (v << 3) | (c - b'0') as u64;
    }
    Some(v)
}

impl<'a> TarReader<'a> {
    pub fn new(ex: &'a mut Extractor) -> TarReader<'a> {
        TarReader { ex, st: St::Header, hdr: Vec::with_capacity(512), meta: Vec::new(), zero_blocks: 0, started: false, long_name: None, long_link: None, pax: Vec::new(), cur_name: String::new(), blocks: 0 }
    }

    fn pax_get(&self, k: &str) -> Option<&Vec<u8>> {
        let mut r = None;
        for (a, v) in self.pax.iter() { if a == k { r = Some(v); } }
        r
    }

    fn parse_pax(&mut self) -> Result<(), XzError> {
        let d = std::mem::take(&mut self.meta);
        let mut i = 0usize;
        while i < d.len() {
            // "LEN key=value\n"
            let mut j = i;
            let mut len = 0usize;
            while j < d.len() && d[j] >= b'0' && d[j] <= b'9' { len = len.saturating_mul(10).saturating_add((d[j] - b'0') as usize); j += 1; }
            if j == i || j >= d.len() || d[j] != b' ' || len < j - i + 3 || i + len > d.len() { return Err(XzError::Corrupt("pax header record")); }
            let rec = &d[j + 1..i + len - 1];
            if let Some(eq) = rec.iter().position(|x| *x == b'=') {
                let k = String::from_utf8_lossy(&rec[..eq]).to_string();
                self.pax.push((k, rec[eq + 1..].to_vec()));
            }
            i += len;
        }
        Ok(())
    }

    fn header(&mut self) -> Result<(), XzError> {
        let h = std::mem::take(&mut self.hdr);
        self.blocks += 1;
        if h.iter().all(|b| *b == 0) {
            self.zero_blocks += 1;
            if self.zero_blocks >= 2 { self.st = St::End; }
            self.hdr = h;
            self.hdr.clear();
            return Ok(());
        }
        self.zero_blocks = 0;
        let want = match num(&h[148..156]) { Some(v) => v, None => return Err(if self.started { XzError::Corrupt("tar header checksum") } else { XzError::Format }) };
        let mut sum_u = 0u64;
        let mut sum_s = 0i64;
        for (i, b) in h.iter().enumerate() {
            let v = if (148..156).contains(&i) { b' ' } else { *b };
            sum_u += v as u64;
            sum_s += (v as i8) as i64;
        }
        if want != sum_u && (want as i64) != sum_s { return Err(if self.started { XzError::Corrupt("tar header checksum") } else { XzError::Format }); }
        self.started = true;
        let typ = h[156];
        let size = match num(&h[124..136]) { Some(v) => v, None => return Err(XzError::Corrupt("tar size field")) };
        let pad = ((512 - (size % 512)) % 512) as usize;
        if typ == b'x' || typ == b'g' || typ == b'L' || typ == b'K' {
            if size as usize > MAX_META || size > MAX_META as u64 { return Err(XzError::Corrupt("tar metadata record is too large")); }
            self.meta.clear();
            self.st = if size == 0 { self.finish_meta(typ)?; St::Header } else { St::Meta { left: size, pad, what: typ } };
            self.hdr.clear();
            return Ok(());
        }
        let mut name = cstr(&h[0..100]).to_vec();
        if &h[257..263] == b"ustar\0" {
            let prefix = cstr(&h[345..500]);
            if !prefix.is_empty() { let mut n = prefix.to_vec(); n.push(b'/'); n.extend_from_slice(&name); name = n; }
        }
        let mut link = cstr(&h[157..257]).to_vec();
        let mut size = size;
        if let Some(n) = self.long_name.take() { name = n; }
        if let Some(l) = self.long_link.take() { link = l; }
        if let Some(p) = self.pax_get("path") { name = p.clone(); }
        if let Some(p) = self.pax_get("linkpath") { link = p.clone(); }
        if let Some(p) = self.pax_get("size") {
            match String::from_utf8_lossy(p).trim().parse::<u64>() { Ok(v) => size = v, Err(_) => return Err(XzError::Corrupt("pax size")) }
        }
        let mtime = match self.pax_get("mtime") { Some(p) => String::from_utf8_lossy(p).split('.').next().unwrap_or("0").parse::<i64>().unwrap_or(0), None => num(&h[136..148]).unwrap_or(0) as i64 };
        self.pax.clear();
        let mode = num(&h[100..108]).unwrap_or(0o644) as u32;
        let mut kind = match typ {
            0 | b'0' | b'7' => Kind::File,
            b'1' => Kind::Hardlink,
            b'2' => Kind::Symlink,
            b'3' | b'4' => Kind::Device,
            b'5' => Kind::Dir,
            b'6' => Kind::Fifo,
            _ => Kind::Other,
        };
        if kind == Kind::File && name.last() == Some(&b'/') { kind = Kind::Dir; }
        let e = Entry { name, kind, mode: if mode == 0 && kind == Kind::Dir { 0o755 } else { mode }, size, link, mtime, backslash_is_sep: false };
        self.cur_name = String::from_utf8_lossy(&e.name).to_string();
        let skip_size = if kind == Kind::Hardlink || kind == Kind::Symlink || kind == Kind::Dir { 0 } else { size };
        // old tars give hard links the size of the file they link to; the data is not there
        let size_in_stream = if kind == Kind::Hardlink { 0 } else { size };
        let _ = skip_size;
        let verdict = self.ex.begin(&e)?;
        let write = matches!(verdict, Verdict::Data);
        if size_in_stream == 0 {
            if write { self.ex.end()?; }
            self.st = St::Header;
        } else {
            let pad = ((512 - (size_in_stream % 512)) % 512) as usize;
            self.st = St::Data { left: size_in_stream, pad, write };
        }
        self.hdr = h;
        self.hdr.clear();
        Ok(())
    }

    fn finish_meta(&mut self, what: u8) -> Result<(), XzError> {
        match what {
            b'x' => self.parse_pax()?,
            b'g' => { self.meta.clear(); } // global pax headers are ignored: they must not decide where files go
            b'L' => { let n = cstr(&self.meta).to_vec(); self.long_name = Some(n); self.meta.clear(); }
            _ => { let n = cstr(&self.meta).to_vec(); self.long_link = Some(n); self.meta.clear(); }
        }
        Ok(())
    }
}

impl<'a> Sink for TarReader<'a> {
    fn write(&mut self, d: &[u8]) -> Result<(), XzError> {
        let mut i = 0usize;
        while i < d.len() {
            match self.st {
                St::End => return Ok(()),
                St::Header => {
                    let need = 512 - self.hdr.len();
                    let k = if d.len() - i < need { d.len() - i } else { need };
                    self.hdr.extend_from_slice(&d[i..i + k]);
                    i += k;
                    if self.hdr.len() == 512 { self.header()?; }
                }
                St::Data { left, pad, write } => {
                    let k = if ((d.len() - i) as u64) < left { d.len() - i } else { left as usize };
                    if write { self.ex.data(&d[i..i + k])?; }
                    i += k;
                    let left = left - k as u64;
                    if left == 0 {
                        if write { self.ex.end()?; }
                        self.st = if pad > 0 { St::Meta { left: pad as u64, pad: 0, what: 0 } } else { St::Header };
                    } else {
                        self.st = St::Data { left, pad, write };
                    }
                }
                St::Meta { left, pad, what } => {
                    let k = if ((d.len() - i) as u64) < left { d.len() - i } else { left as usize };
                    if what != 0 { self.meta.extend_from_slice(&d[i..i + k]); }
                    i += k;
                    let left = left - k as u64;
                    if left == 0 {
                        if what != 0 { self.finish_meta(what)?; }
                        self.st = if pad > 0 { St::Meta { left: pad as u64, pad: 0, what: 0 } } else { St::Header };
                    } else {
                        self.st = St::Meta { left, pad, what };
                    }
                }
            }
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), XzError> {
        match self.st {
            St::End => Ok(()),
            St::Header if self.hdr.is_empty() => Ok(()),
            _ => {
                if self.started || !self.hdr.is_empty() {
                    if let St::Data { write: true, .. } = self.st { let n = self.cur_name.clone(); let _ = self.ex.fail_current(&n, "size-mismatch", "the archive ends inside this file"); }
                    Err(XzError::Truncated)
                } else { Err(XzError::Format) }
            }
        }
    }
}
