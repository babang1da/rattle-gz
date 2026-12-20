// Zstandard (RFC 8878) decoder: frames, blocks, literals (raw, RLE, Huffman 1 and 4 streams), sequences with FSE
// (predefined, RLE, compressed, repeat), repeat offsets, checksums, skippable frames, dictionaries.
// Written from the RFC. Untrusted input is expected: the window size, the total output and every length are checked.
pub mod entropy;
pub mod io;
pub mod xxh;

pub use io::{Reader, Sink, Source, ZError};
use entropy::{build_fse, load64, read_huf, read_norm, huf_stream, huf_streams4, Ent, Huf, Rev, E};

pub const BLOCK_MAX: usize = 1 << 17;
const SLACK: usize = 64;
pub const DEFAULT_MAX_WINDOW: u64 = 1 << 27;

fn bad<T>(why: &'static str) -> Result<T, E> { Err(ZError::Corrupt(why)) }

#[derive(Clone, Copy)]
pub struct SeqEnt { pub next: u16, pub nb: u8, pub extra: u8, pub base: u32 }

#[derive(Clone)]
pub struct SeqTab { pub e: Vec<SeqEnt>, pub al: u32, pub valid: bool }

impl SeqTab {
    fn new() -> SeqTab { SeqTab { e: Vec::new(), al: 0, valid: false } }
}

/// What persists from block to block: the Huffman table, the three sequence tables and the repeat offsets.
#[derive(Clone)]
pub struct Tables { pub huf: Huf, pub huf_valid: bool, pub ll: SeqTab, pub of: SeqTab, pub ml: SeqTab, pub reps: [u32; 3] }

impl Tables {
    pub fn new() -> Tables { Tables { huf: Huf::new(), huf_valid: false, ll: SeqTab::new(), of: SeqTab::new(), ml: SeqTab::new(), reps: [1, 4, 8] } }
}

#[derive(Clone)]
pub struct Dict { pub id: u32, pub content: Vec<u8>, pub tables: Tables }

pub struct Opts {
    pub max_window: u64, // frames that need a larger window are refused
    pub max_out: u64,    // 0 = no limit on the total output
    pub dict: Option<Dict>,
    pub scan_only: bool, // read frame and block headers only (for -l)
}

impl Opts {
    pub fn new() -> Opts { Opts { max_window: DEFAULT_MAX_WINDOW, max_out: 0, dict: None, scan_only: false } }
}

#[derive(Clone)]
pub struct FrameInfo {
    pub skippable: bool,
    pub comp: u64,          // bytes of the frame in the input, header included
    pub out: Option<u64>,   // decoded bytes (None: not known without decoding)
    pub window: u64,
    pub dict_id: u32,
    pub checksum: bool,
}

pub struct Report { pub frames: Vec<FrameInfo>, pub out_bytes: u64 }

// ---------------------------------------------------------------- code tables

const LL_BASE: [u32; 36] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 18, 20, 22, 24, 28, 32, 40, 48, 64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384, 32768, 65536];
const LL_BITS: [u8; 36] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 3, 3, 4, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
const ML_BASE: [u32; 53] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 37, 39, 41, 43, 47, 51, 59, 67, 83, 99, 131, 259, 515, 1027, 2051, 4099, 8195, 16387, 32771, 65539];
const ML_BITS: [u8; 53] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 3, 3, 4, 4, 5, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];

const LL_DEFAULT: [i16; 36] = [4, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3, 2, 1, 1, 1, 1, 1, -1, -1, -1, -1];
const ML_DEFAULT: [i16; 53] = [1, 4, 3, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, -1, -1, -1, -1, -1, -1, -1];
const OF_DEFAULT: [i16; 29] = [1, 1, 1, 1, 1, 1, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, -1, -1, -1, -1, -1];

const KIND_LL: u8 = 0;
const KIND_OF: u8 = 1;
const KIND_ML: u8 = 2;

fn seq_ent(kind: u8, sym: usize) -> SeqEnt {
    match kind {
        KIND_LL => SeqEnt { next: 0, nb: 0, extra: LL_BITS[sym], base: LL_BASE[sym] },
        KIND_ML => SeqEnt { next: 0, nb: 0, extra: ML_BITS[sym], base: ML_BASE[sym] },
        _ => SeqEnt { next: 0, nb: 0, extra: sym as u8, base: 1u32 << sym },
    }
}
fn max_sym(kind: u8) -> usize { match kind { KIND_LL => 35, KIND_ML => 52, _ => 31 } }
fn max_al(kind: u8) -> u32 { match kind { KIND_OF => 8, _ => 9 } }

/// Builds a sequence table from a normalized distribution.
fn make_table(kind: u8, norm: &[i16; 256], nsym: usize, al: u32, tmp: &mut Vec<Ent>, t: &mut SeqTab) -> Result<(), E> {
    if nsym > max_sym(kind) + 1 { return bad("sequence table has too many symbols"); }
    build_fse(norm, nsym, al, tmp)?;
    t.e.clear();
    for k in 0..tmp.len() {
        let mut s = seq_ent(kind, tmp[k].sym as usize);
        s.next = tmp[k].next;
        s.nb = tmp[k].nb;
        t.e.push(s);
    }
    t.al = al;
    t.valid = true;
    Ok(())
}

fn predefined(kind: u8, tmp: &mut Vec<Ent>) -> SeqTab {
    let mut norm = [0i16; 256];
    let (src, al): (&[i16], u32) = match kind { KIND_LL => (&LL_DEFAULT[..], 6), KIND_ML => (&ML_DEFAULT[..], 6), _ => (&OF_DEFAULT[..], 5) };
    for k in 0..src.len() { norm[k] = src[k]; }
    let mut t = SeqTab::new();
    // the tables are fixed by the format, so building them cannot fail
    let _ = make_table(kind, &norm, src.len(), al, tmp, &mut t);
    t
}

// ---------------------------------------------------------------- dictionaries

pub fn parse_dict(raw: &[u8]) -> Result<Dict, E> {
    if raw.len() < 8 || raw[0..4] != [0x37, 0xA4, 0x30, 0xEC] {
        // a raw content dictionary
        if raw.is_empty() { return bad("empty dictionary"); }
        return Ok(Dict { id: 0, content: raw.to_vec(), tables: Tables::new() });
    }
    let id = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
    let mut d = raw.to_vec();
    d.extend_from_slice(&[0u8; 8]);
    let end = raw.len();
    let mut t = Tables::new();
    let mut p = 8usize;
    p += read_huf(&d[p..], end - p, &mut t.huf)?;
    t.huf_valid = true;
    let mut norm = [0i16; 256];
    let mut tmp: Vec<Ent> = Vec::new();
    for kind in [KIND_OF, KIND_ML, KIND_LL] {
        let (al, nsym, used) = read_norm(&d[p..], end - p, max_sym(kind), max_al(kind), &mut norm)?;
        let tab = match kind { KIND_OF => &mut t.of, KIND_ML => &mut t.ml, _ => &mut t.ll };
        make_table(kind, &norm, nsym, al, &mut tmp, tab)?;
        p += used;
    }
    if p + 12 > end { return Err(ZError::Truncated); }
    let content = raw[p + 12..].to_vec();
    for k in 0..3 {
        let r = u32::from_le_bytes([raw[p + 4 * k], raw[p + 4 * k + 1], raw[p + 4 * k + 2], raw[p + 4 * k + 3]]);
        if r == 0 || r as usize > content.len() { return bad("dictionary repeat offset"); }
        t.reps[k] = r;
    }
    Ok(Dict { id, content, tables: t })
}

/// Copies `ml` bytes from `src` to `dst` = `src + off` where the ranges overlap (off < ml): the last `off` bytes repeat.
fn copy_overlap(buf: &mut [u8], src: usize, dst: usize, off: usize, ml: usize) {
    if off == 1 {
        let b = buf[src];
        for k in 0..ml { buf[dst + k] = b; }
        return;
    }
    let mut done = 0usize;
    while done < ml {
        let n = if off + done < ml - done { off + done } else { ml - done };
        buf.copy_within(src..src + n, dst + done);
        done += n;
    }
}

// ---------------------------------------------------------------- the decoder

struct Hdr { window: u64, fcs: Option<u64>, checksum: bool, dict_id: u32, size: usize }

fn parse_header(d: &[u8]) -> Result<Hdr, E> {
    if d.len() < 5 { return Err(ZError::Truncated); }
    let fhd = d[4];
    if fhd & 8 != 0 { return bad("reserved frame header bit set"); }
    let single = fhd & 0x20 != 0;
    let dsz = match fhd & 3 { 0 => 0usize, 1 => 1, 2 => 2, _ => 4 };
    let fsz = match fhd >> 6 { 0 => if single { 1usize } else { 0 }, 1 => 2, 2 => 4, _ => 8 };
    let size = 5 + (if single { 0 } else { 1 }) + dsz + fsz;
    if d.len() < size { return Err(ZError::Truncated); }
    let mut p = 5usize;
    let mut wd = 0u8;
    if !single { wd = d[p]; p += 1; }
    let mut dict_id = 0u32;
    for k in 0..dsz { dict_id |= (d[p + k] as u32) << (8 * k); }
    p += dsz;
    let mut fv = 0u64;
    for k in 0..fsz { fv |= (d[p + k] as u64) << (8 * k); }
    let fcs = if fsz == 0 { None } else { Some(if fsz == 2 { fv + 256 } else { fv }) };
    let window = if single {
        match fcs { Some(f) => f, None => 0 }
    } else {
        let exp = (wd >> 3) as u32;
        let mant = (wd & 7) as u64;
        let base = 1u64 << (10 + exp);
        base + (base >> 3) * mant
    };
    Ok(Hdr { window, fcs, checksum: fhd & 4 != 0, dict_id, size })
}

pub struct Dec<'o> {
    o: &'o Opts,
    buf: Vec<u8>,
    len: usize,
    flushed: usize,
    win: usize,
    dict_keep: usize,
    cap: usize,
    blockmax: usize,
    hash: xxh::Xxh64,
    check: bool,
    lits: Vec<u8>,
    nlits: usize,
    blk: Vec<u8>,
    t: Tables,
    pre_ll: SeqTab,
    pre_of: SeqTab,
    pre_ml: SeqTab,
    tmp: Vec<Ent>,
    norm: [i16; 256],
}

impl<'o> Dec<'o> {
    pub fn new(o: &'o Opts) -> Dec<'o> {
        let mut tmp = Vec::new();
        Dec {
            o, buf: Vec::new(), len: 0, flushed: 0, win: 0, dict_keep: 0, cap: 0, blockmax: 0, hash: xxh::Xxh64::new(), check: false,
            lits: Vec::new(), nlits: 0, blk: Vec::new(), t: Tables::new(),
            pre_ll: predefined(KIND_LL, &mut tmp), pre_of: predefined(KIND_OF, &mut tmp), pre_ml: predefined(KIND_ML, &mut tmp),
            tmp, norm: [0i16; 256],
        }
    }

    fn flush(&mut self, sink: &mut dyn Sink) -> Result<(), E> {
        if self.len > self.flushed {
            let s = &self.buf[self.flushed..self.len];
            if self.check { self.hash.update(s); }
            sink.write(s)?;
            self.flushed = self.len;
        }
        Ok(())
    }

    /// Makes room for `need` more bytes at `len` (plus slack): grows the buffer up to its cap, then flushes and slides.
    fn ensure(&mut self, sink: &mut dyn Sink, need: usize) -> Result<(), E> {
        let want = self.len + need + SLACK;
        if want <= self.buf.len() { return Ok(()); }
        if want <= self.cap {
            let dbl = if self.buf.len() * 2 > (1 << 16) { self.buf.len() * 2 } else { 1 << 16 };
            let n = if dbl > self.cap { self.cap } else { dbl };
            self.buf.resize(if n > want { n } else { want }, 0);
            return Ok(());
        }
        self.flush(sink)?;
        let keep = if self.len < self.win { self.len } else { self.win };
        self.dict_keep = 0;
        if keep < self.len { self.buf.copy_within(self.len - keep..self.len, 0); }
        self.len = keep;
        self.flushed = keep;
        let want = keep + need + SLACK;
        if want > self.buf.len() { self.buf.resize(want, 0); }
        Ok(())
    }

    fn start_frame(&mut self, h: &Hdr) -> Result<(), E> {
        if h.window > self.o.max_window { return Err(ZError::Memory(h.window)); }
        self.win = h.window as usize;
        self.blockmax = if self.win < BLOCK_MAX { self.win } else { BLOCK_MAX };
        self.check = h.checksum;
        self.hash = xxh::Xxh64::new();
        self.len = 0;
        self.flushed = 0;
        self.dict_keep = 0;
        match &self.o.dict {
            Some(d) => {
                if h.dict_id != 0 && h.dict_id != d.id { return bad("the frame needs a different dictionary"); }
                self.t = d.tables.clone();
            }
            None => {
                if h.dict_id != 0 { return bad("the frame needs a dictionary (use -D)"); }
                self.t = Tables::new();
            }
        }
        if let Some(d) = &self.o.dict {
            let keep = d.content.len();
            let from = 0usize;
            if self.buf.len() < keep + SLACK + BLOCK_MAX { self.buf.resize(keep + SLACK + BLOCK_MAX, 0); }
            self.buf[..keep].copy_from_slice(&d.content[from..]);
            self.len = keep;
            self.flushed = keep;
            self.dict_keep = keep;
        }
        let extra = if self.win / 2 > (1 << 20) { self.win / 2 } else { 1 << 20 };
        let mut cap = self.win.saturating_add(self.dict_keep).saturating_add(extra).saturating_add(SLACK + BLOCK_MAX);
        if let Some(f) = h.fcs {
            let tot = (self.len as u64).saturating_add(f).saturating_add((SLACK + BLOCK_MAX) as u64);
            if tot < cap as u64 { cap = tot as usize; }
        }
        self.cap = cap;
        Ok(())
    }

    // ------------------------------------------------------------ literals

    /// Decodes the literals section of `blk[..size]` into `self.lits`; returns the offset of the sequences section.
    fn literals(&mut self, blk: &[u8], size: usize) -> Result<usize, E> {
        if size < 1 { return bad("empty block"); }
        let b0 = blk[0] as usize;
        let typ = b0 & 3;
        let sf = (b0 >> 2) & 3;
        if typ < 2 {
            let (hdr, regen) = match sf {
                0 | 2 => (1usize, b0 >> 3),
                1 => { if size < 2 { return bad("short literals header"); } (2usize, (b0 >> 4) | ((blk[1] as usize) << 4)) }
                _ => { if size < 3 { return bad("short literals header"); } (3usize, (b0 >> 4) | ((blk[1] as usize) << 4) | ((blk[2] as usize) << 12)) }
            };
            if regen > self.blockmax { return bad("literals larger than the block"); }
            self.lits.clear();
            self.nlits = regen;
            if typ == 0 {
                if hdr + regen > size { return bad("raw literals run past the block"); }
                self.lits.extend_from_slice(&blk[hdr..hdr + regen]);
                self.lits.extend_from_slice(&[0u8; 16]);
                return Ok(hdr + regen);
            }
            if hdr + 1 > size { return bad("RLE literals run past the block"); }
            self.lits.resize(regen + 16, blk[hdr]);
            return Ok(hdr + 1);
        }
        let (hdr, streams, regen, comp): (usize, usize, usize, usize);
        match sf {
            0 | 1 => {
                if size < 3 { return bad("short literals header"); }
                let v = b0 | ((blk[1] as usize) << 8) | ((blk[2] as usize) << 16);
                hdr = 3; streams = if sf == 0 { 1 } else { 4 }; regen = (v >> 4) & 0x3FF; comp = (v >> 14) & 0x3FF;
            }
            2 => {
                if size < 4 { return bad("short literals header"); }
                let v = b0 | ((blk[1] as usize) << 8) | ((blk[2] as usize) << 16) | ((blk[3] as usize) << 24);
                hdr = 4; streams = 4; regen = (v >> 4) & 0x3FFF; comp = (v >> 18) & 0x3FFF;
            }
            _ => {
                if size < 5 { return bad("short literals header"); }
                let v = b0 | ((blk[1] as usize) << 8) | ((blk[2] as usize) << 16) | ((blk[3] as usize) << 24) | ((blk[4] as usize) << 32);
                hdr = 5; streams = 4; regen = (v >> 4) & 0x3FFFF; comp = (v >> 22) & 0x3FFFF;
            }
        }
        if regen > self.blockmax { return bad("literals larger than the block"); }
        if hdr + comp > size { return bad("compressed literals run past the block"); }
        let end = hdr + comp;
        let mut p = hdr;
        if typ == 2 {
            let used = read_huf(&blk[p..], end - p, &mut self.t.huf)?;
            self.t.huf_valid = true;
            p += used;
        } else if !self.t.huf_valid {
            return bad("literals reuse a Huffman table that was never sent");
        }
        self.lits.clear();
        self.lits.resize(regen + 16, 0);
        self.nlits = regen;
        if streams == 1 {
            if p >= end { return bad("empty literals stream"); }
            huf_stream(&self.t.huf, blk, p, end, &mut self.lits[..regen])?;
        } else {
            if end < p + 6 + 3 || regen < 6 { return bad("short four-stream literals"); }
            let l1 = blk[p] as usize | ((blk[p + 1] as usize) << 8);
            let l2 = blk[p + 2] as usize | ((blk[p + 3] as usize) << 8);
            let l3 = blk[p + 4] as usize | ((blk[p + 5] as usize) << 8);
            let s1 = p + 6;
            let e1 = s1 + l1;
            let e2 = e1 + l2;
            let e3 = e2 + l3;
            if e3 >= end { return bad("literals stream sizes run past the block"); }
            let seg = (regen + 3) / 4;
            let (o1, rest) = self.lits[..regen].split_at_mut(seg);
            let (o2, rest) = rest.split_at_mut(seg);
            let (o3, o4) = rest.split_at_mut(seg);
            huf_streams4(&self.t.huf, blk, [s1, e1, e2, e3, end], o1, o2, o3, o4)?;
        }
        Ok(end)
    }

    // ------------------------------------------------------------ sequences

    fn load_table(&mut self, kind: u8, mode: u8, blk: &[u8], p: usize, size: usize) -> Result<usize, E> {
        match mode {
            0 => {
                let src = match kind { KIND_LL => &self.pre_ll, KIND_OF => &self.pre_of, _ => &self.pre_ml };
                let dst = match kind { KIND_LL => &mut self.t.ll, KIND_OF => &mut self.t.of, _ => &mut self.t.ml };
                dst.clone_from(src);
                Ok(p)
            }
            1 => {
                if p >= size { return bad("short sequence table"); }
                let s = blk[p] as usize;
                if s > max_sym(kind) { return bad("RLE sequence symbol out of range"); }
                let dst = match kind { KIND_LL => &mut self.t.ll, KIND_OF => &mut self.t.of, _ => &mut self.t.ml };
                dst.e.clear();
                dst.e.push(seq_ent(kind, s));
                dst.al = 0;
                dst.valid = true;
                Ok(p + 1)
            }
            2 => {
                if p >= size { return bad("short sequence table"); }
                let (al, nsym, used) = read_norm(&blk[p..], size - p, max_sym(kind), max_al(kind), &mut self.norm)?;
                let dst = match kind { KIND_LL => &mut self.t.ll, KIND_OF => &mut self.t.of, _ => &mut self.t.ml };
                make_table(kind, &self.norm, nsym, al, &mut self.tmp, dst)?;
                Ok(p + used)
            }
            _ => {
                let t = match kind { KIND_LL => &self.t.ll, KIND_OF => &self.t.of, _ => &self.t.ml };
                if !t.valid { return bad("a sequence table is reused before it was sent"); }
                Ok(p)
            }
        }
    }

    fn compressed_block(&mut self, size: usize) -> Result<(), E> {
        let blk = std::mem::take(&mut self.blk);
        let r = self.cblock(&blk, size);
        self.blk = blk;
        r
    }

    fn cblock(&mut self, blk: &[u8], size: usize) -> Result<(), E> {
        let mut p = self.literals(blk, size)?;
        let limit = self.len + self.blockmax;
        if p >= size { return bad("block has no sequences section"); }
        let b0 = blk[p] as usize;
        p += 1;
        let nseq: usize;
        if b0 == 0 { nseq = 0; }
        else if b0 < 128 { nseq = b0; }
        else if b0 < 255 {
            if p >= size { return bad("short sequence count"); }
            nseq = ((b0 - 128) << 8) + blk[p] as usize;
            p += 1;
        } else {
            if p + 2 > size { return bad("short sequence count"); }
            nseq = blk[p] as usize + ((blk[p + 1] as usize) << 8) + 0x7F00;
            p += 2;
        }
        if nseq == 0 {
            if p != size { return bad("bytes after a block without sequences"); }
            if self.len + self.nlits > limit { return bad("block output too large"); }
            let n = self.nlits;
            self.buf[self.len..self.len + n].copy_from_slice(&self.lits[..n]);
            self.len += n;
            return Ok(());
        }
        if p >= size { return bad("short sequence header"); }
        let modes = blk[p];
        p += 1;
        if modes & 3 != 0 { return bad("reserved bits of the sequence modes are set"); }
        p = self.load_table(KIND_LL, modes >> 6, blk, p, size)?;
        p = self.load_table(KIND_OF, (modes >> 4) & 3, blk, p, size)?;
        p = self.load_table(KIND_ML, (modes >> 2) & 3, blk, p, size)?;
        let mut rev = Rev::new(blk, p, size)?;
        let (al_ll, al_of, al_ml) = (self.t.ll.al, self.t.of.al, self.t.ml.al);
        let mut sll = rev.read(al_ll) as usize;
        let mut sof = rev.read(al_of) as usize;
        let mut sml = rev.read(al_ml) as usize;
        if rev.over { return bad("sequence stream too short"); }
        let lits = &self.lits[..];
        let nlits = self.nlits;
        let llt = &self.t.ll.e[..];
        let oft = &self.t.of.e[..];
        let mlt = &self.t.ml.e[..];
        let win = self.win + self.dict_keep;
        let buf = &mut self.buf[..];
        let mut len = self.len;
        let mut lp = 0usize;
        let (mut r0, mut r1, mut r2) = (self.t.reps[0], self.t.reps[1], self.t.reps[2]);
        let mut pos = rev.pos;
        let lo = rev.lo;
        let d = rev.d;
        for i in 0..nseq {
            let el = llt[sll];
            let eo = oft[sof];
            let em = mlt[sml];
            let ofv: u64;
            let ml: usize;
            let ll: usize;
            if i + 1 < nseq && pos - lo >= 96 {
                // two loads cover the three extra-bit fields and the three state updates of a sequence
                let (ofb, mlb, llb) = (eo.extra as u32, em.extra as u32, el.extra as u32);
                pos -= (ofb + mlb) as usize;
                let w = load64(d, pos >> 3) >> (pos & 7);
                ofv = eo.base as u64 + ((w >> mlb) & ((1u64 << ofb) - 1));
                ml = em.base as usize + (w & ((1u64 << mlb) - 1)) as usize;
                let (nl, nm, no) = (el.nb as u32, em.nb as u32, eo.nb as u32);
                pos -= (llb + nl + nm + no) as usize;
                let w2 = load64(d, pos >> 3) >> (pos & 7);
                ll = el.base as usize + ((w2 >> (nl + nm + no)) & ((1u64 << llb) - 1)) as usize;
                sll = el.next as usize + ((w2 >> (nm + no)) & ((1u64 << nl) - 1)) as usize;
                sml = em.next as usize + ((w2 >> no) & ((1u64 << nm) - 1)) as usize;
                sof = eo.next as usize + (w2 & ((1u64 << no) - 1)) as usize;
            } else {
                rev.pos = pos;
                ofv = eo.base as u64 + rev.read(eo.extra as u32);
                ml = em.base as usize + rev.read(em.extra as u32) as usize;
                ll = el.base as usize + rev.read(el.extra as u32) as usize;
                if i + 1 < nseq {
                    sll = el.next as usize + rev.read(el.nb as u32) as usize;
                    sml = em.next as usize + rev.read(em.nb as u32) as usize;
                    sof = eo.next as usize + rev.read(eo.nb as u32) as usize;
                }
                pos = rev.pos;
            }
            let off: u32;
            if ofv > 3 {
                off = (ofv - 3) as u32;
                r2 = r1;
                r1 = r0;
                r0 = off;
            } else {
                let idx = ofv as usize - 1 + if ll == 0 { 1 } else { 0 };
                if idx == 0 { off = r0; }
                else {
                    let t = if idx == 1 { r1 } else if idx == 2 { r2 } else { r0.wrapping_sub(1) };
                    if t == 0 { return bad("repeat offset of zero"); }
                    if idx >= 2 { r2 = r1; }
                    r1 = r0;
                    r0 = t;
                    off = t;
                }
            }
            if ll > nlits - lp { return bad("sequence uses more literals than the block has"); }
            if len + ll + ml > limit { return bad("block output too large"); }
            // literals: the buffers have 16 bytes of slack, so copying 16 at a time may overshoot
            if ll <= 16 {
                let a = load64(lits, lp);
                let b = load64(lits, lp + 8);
                buf[len..len + 8].copy_from_slice(&a.to_le_bytes());
                buf[len + 8..len + 16].copy_from_slice(&b.to_le_bytes());
            } else {
                buf[len..len + ll].copy_from_slice(&lits[lp..lp + ll]);
            }
            lp += ll;
            len += ll;
            let off = off as usize;
            if off > len || off > win { return bad("match offset reaches before the window"); }
            let src = len - off;
            if off >= 16 {
                if ml > 192 {
                    if off >= ml { buf.copy_within(src..src + ml, len); } else { copy_overlap(buf, src, len, off, ml); }
                } else {
                    let mut s = src;
                    let mut dd = len;
                    let end = len + ml;
                    loop {
                        let a = load64(buf, s);
                        let b = load64(buf, s + 8);
                        buf[dd..dd + 8].copy_from_slice(&a.to_le_bytes());
                        buf[dd + 8..dd + 16].copy_from_slice(&b.to_le_bytes());
                        s += 16;
                        dd += 16;
                        if dd >= end { break; }
                    }
                }
            } else if off >= ml {
                buf.copy_within(src..src + ml, len);
            } else {
                copy_overlap(buf, src, len, off, ml);
            }
            len += ml;
        }
        rev.pos = pos;
        if !rev.done() { return bad("sequence stream not fully used"); }
        let rest = nlits - lp;
        if len + rest > limit { return bad("block output too large"); }
        buf[len..len + rest].copy_from_slice(&lits[lp..nlits]);
        len += rest;
        self.len = len;
        self.t.reps = [r0, r1, r2];
        Ok(())
    }

    // ------------------------------------------------------------ frames

    fn frame<I: Source>(&mut self, inp: &mut I, sink: &mut dyn Sink, h: &Hdr, out_total: &mut u64) -> Result<u64, E> {
        self.start_frame(h)?;
        let mut frame_out = 0u64;
        loop {
            if inp.fill(3) < 3 { return Err(ZError::Truncated); }
            let (last, typ, size) = {
                let d = inp.data();
                let v = d[0] as usize | ((d[1] as usize) << 8) | ((d[2] as usize) << 16);
                (v & 1 != 0, (v >> 1) & 3, v >> 3)
            };
            inp.consume(3);
            if typ == 3 { return bad("reserved block type"); }
            if size > self.blockmax { return bad("block larger than the window or 128 KiB"); }
            let mut before = self.len;
            match typ {
                0 => {
                    if inp.fill(size) < size { return Err(ZError::Truncated); }
                    self.ensure(sink, size)?;
                    before = self.len;
                    let n = self.len;
                    self.buf[n..n + size].copy_from_slice(&inp.data()[..size]);
                    self.len += size;
                    inp.consume(size);
                }
                1 => {
                    if inp.fill(1) < 1 { return Err(ZError::Truncated); }
                    self.ensure(sink, size)?;
                    before = self.len;
                    let b = inp.data()[0];
                    let n = self.len;
                    for k in 0..size { self.buf[n + k] = b; }
                    self.len += size;
                    inp.consume(1);
                }
                _ => {
                    if inp.fill(size) < size { return Err(ZError::Truncated); }
                    self.blk.clear();
                    self.blk.extend_from_slice(&inp.data()[..size]);
                    self.blk.extend_from_slice(&[0u8; 8]);
                    inp.consume(size);
                    self.ensure(sink, self.blockmax)?;
                    before = self.len;
                    self.compressed_block(size)?;
                }
            }
            let produced = (self.len - before) as u64;
            frame_out += produced;
            if self.o.max_out != 0 && out_total.saturating_add(frame_out) > self.o.max_out { return Err(ZError::OutputLimit); }
            if let Some(f) = h.fcs { if frame_out > f { return bad("frame is larger than its declared content size"); } }
            if last { break; }
        }
        self.flush(sink)?;
        if let Some(f) = h.fcs { if frame_out != f { return bad("frame is smaller than its declared content size"); } }
        if h.checksum {
            if inp.fill(4) < 4 { return Err(ZError::Truncated); }
            let want = { let d = inp.data(); u32::from_le_bytes([d[0], d[1], d[2], d[3]]) };
            inp.consume(4);
            if want != self.hash.digest() as u32 { return bad("content checksum mismatch"); }
        }
        *out_total += frame_out;
        Ok(frame_out)
    }
}

/// Skips `n` bytes of the input.
fn skip<I: Source>(inp: &mut I, mut n: u64) -> Result<(), E> {
    while n > 0 {
        let want = if n > (1 << 16) { 1usize << 16 } else { n as usize };
        let got = inp.fill(want);
        if got == 0 { return Err(ZError::Truncated); }
        let k = if got < want { got } else { want };
        inp.consume(k);
        n -= k as u64;
    }
    Ok(())
}

/// Decodes every frame of the input (zstd frames and skippable frames, one after the other) to the sink.
pub fn decode<I: Source>(inp: &mut I, sink: &mut dyn Sink, o: &Opts) -> Result<Report, E> {
    let mut rep = Report { frames: Vec::new(), out_bytes: 0 };
    let mut dec = Dec::new(o);
    loop {
        let n = inp.fill(8);
        if n == 0 {
            if rep.frames.is_empty() { return Err(ZError::Truncated); }
            break;
        }
        if n < 4 { return Err(ZError::Truncated); }
        let start = inp.offset();
        let magic = { let d = inp.data(); u32::from_le_bytes([d[0], d[1], d[2], d[3]]) };
        if magic & 0xFFFFFFF0 == 0x184D2A50 {
            if n < 8 { return Err(ZError::Truncated); }
            let sz = { let d = inp.data(); u32::from_le_bytes([d[4], d[5], d[6], d[7]]) } as u64;
            inp.consume(8);
            skip(inp, sz)?;
            rep.frames.push(FrameInfo { skippable: true, comp: inp.offset() - start, out: Some(0), window: 0, dict_id: 0, checksum: false });
            continue;
        }
        if magic != 0xFD2FB528 { return Err(ZError::Format); }
        inp.fill(18);
        let h = parse_header(inp.data())?;
        inp.consume(h.size);
        let out = if o.scan_only {
            if h.window > o.max_window { return Err(ZError::Memory(h.window)); }
            let bm = if h.window < BLOCK_MAX as u64 { h.window } else { BLOCK_MAX as u64 };
            loop {
                if inp.fill(3) < 3 { return Err(ZError::Truncated); }
                let v = { let d = inp.data(); d[0] as u64 | ((d[1] as u64) << 8) | ((d[2] as u64) << 16) };
                inp.consume(3);
                let typ = (v >> 1) & 3;
                let size = v >> 3;
                if typ == 3 { return bad("reserved block type"); }
                if size > bm { return bad("block larger than the window or 128 KiB"); }
                skip(inp, if typ == 1 { 1 } else { size })?;
                if v & 1 != 0 { break; }
            }
            if h.checksum { skip(inp, 4)?; }
            h.fcs
        } else {
            let mut total = rep.out_bytes;
            let r = dec.frame(inp, sink, &h, &mut total)?;
            rep.out_bytes = total;
            Some(r)
        };
        rep.frames.push(FrameInfo { skippable: false, comp: inp.offset() - start, out, window: h.window, dict_id: h.dict_id, checksum: h.checksum });
    }
    sink.finish()?;
    Ok(rep)
}
