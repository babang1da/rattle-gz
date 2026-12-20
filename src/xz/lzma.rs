// LZMA and LZMA2 decoding (the format of the LZMA SDK, written from its public description).
// Memory model: the dictionary is one buffer that grows up to the dictionary size and then wraps. Bytes leave
// through a `Sink` when a chunk ends or the buffer wraps. Every distance is checked against the bytes decoded so far.

use super::{Input, Sink, XzError};

pub const IS_MATCH: usize = 0; // 12 states x 16 pos states
pub const IS_REP: usize = 192;
pub const IS_REP_G0: usize = 204;
pub const IS_REP_G1: usize = 216;
pub const IS_REP_G2: usize = 228;
pub const IS_REP0_LONG: usize = 240; // 12 x 16
pub const POS_SLOT: usize = 432; // 4 x 64
pub const SPEC: usize = 688; // 115
pub const ALIGN: usize = 803; // 16
pub const MATCH_LEN: usize = 819; // 514
pub const REP_LEN: usize = 1333; // 514
pub const LIT: usize = 1847;

pub enum Status { Limit, EndMarker }

pub struct Dict {
    pub buf: Vec<u8>,
    pub size: usize,
    pub pos: usize,
    pub flushed: usize,
    pub full: usize,
    pub proc: u32,
}

impl Dict {
    pub fn new(size: usize) -> Dict {
        let size = if size < 4096 { 4096 } else { size };
        let first = if size < 65536 { size } else { 65536 };
        Dict { buf: vec![0u8; first], size, pos: 0, flushed: 0, full: 0, proc: 0 }
    }
    pub fn reset(&mut self) { self.pos = 0; self.flushed = 0; self.full = 0; self.proc = 0; }
    pub fn flush(&mut self, sink: &mut dyn Sink) -> Result<(), XzError> {
        if self.pos > self.flushed {
            sink.write(&self.buf[self.flushed..self.pos])?;
            self.flushed = self.pos;
        }
        Ok(())
    }
    /// Makes sure there is room to write at `pos`: grows the buffer, or flushes and wraps it.
    pub fn make_room(&mut self, sink: &mut dyn Sink) -> Result<(), XzError> {
        if self.pos >= self.buf.len() {
            if self.buf.len() < self.size {
                let n = if self.buf.len() * 2 < self.size { self.buf.len() * 2 } else { self.size };
                self.buf.resize(n, 0);
            } else {
                self.flush(sink)?;
                self.pos = 0;
                self.flushed = 0;
            }
        }
        Ok(())
    }
    pub fn add_full(&mut self, n: usize) {
        self.full += n;
        if self.full > self.size { self.full = self.size; }
    }
}

struct Rc { range: u32, code: u32, ip: usize }

impl Rc {
    #[inline(always)]
    fn norm(&mut self, inp: &[u8]) {
        if self.range < (1u32 << 24) {
            self.range <<= 8;
            let b = if self.ip < inp.len() { inp[self.ip] as u32 } else { 0 };
            self.code = (self.code << 8) | b;
            self.ip += 1;
        }
    }
    #[inline(always)]
    fn bit(&mut self, inp: &[u8], probs: &mut [u16], i: usize) -> u32 {
        self.norm(inp);
        let p = probs[i] as u32;
        let bound = (self.range >> 11) * p;
        if self.code < bound {
            self.range = bound;
            probs[i] = (p + ((2048 - p) >> 5)) as u16;
            0
        } else {
            self.range -= bound;
            self.code -= bound;
            probs[i] = (p - (p >> 5)) as u16;
            1
        }
    }
    #[inline(always)]
    fn tree(&mut self, inp: &[u8], probs: &mut [u16], base: usize, bits: u32) -> usize {
        let mut m = 1usize;
        for _ in 0..bits { m = (m << 1) | self.bit(inp, probs, base + m) as usize; }
        m - (1usize << bits)
    }
    #[inline(always)]
    fn rtree(&mut self, inp: &[u8], probs: &mut [u16], base: usize, bits: u32) -> u32 {
        let mut m = 1usize;
        let mut sym = 0u32;
        for i in 0..bits {
            let b = self.bit(inp, probs, base + m);
            m = (m << 1) | b as usize;
            sym |= b << i;
        }
        sym
    }
    #[inline(always)]
    fn direct(&mut self, inp: &[u8], n: u32) -> u32 {
        let mut r = 0u32;
        for _ in 0..n {
            self.norm(inp);
            self.range >>= 1;
            self.code = self.code.wrapping_sub(self.range);
            let mask = 0u32.wrapping_sub(self.code >> 31);
            self.code = self.code.wrapping_add(self.range & mask);
            r = (r << 1).wrapping_add(mask.wrapping_add(1));
        }
        r
    }
    #[inline(always)]
    fn len(&mut self, inp: &[u8], probs: &mut [u16], base: usize, pos_state: usize) -> usize {
        if self.bit(inp, probs, base) == 0 {
            2 + self.tree(inp, probs, base + 2 + (pos_state << 3), 3)
        } else if self.bit(inp, probs, base + 1) == 0 {
            10 + self.tree(inp, probs, base + 2 + 128 + (pos_state << 3), 3)
        } else {
            18 + self.tree(inp, probs, base + 2 + 256, 8)
        }
    }
}

pub struct Lzma {
    probs: Vec<u16>,
    pub lc: u32,
    pub lp: u32,
    pub pb: u32,
    state: usize,
    reps: [u32; 4],
    pending: usize,
    range: u32,
    code: u32,
}

/// Bytes of probability memory for the properties (an estimate for memory limits).
pub fn probs_bytes(lc: u32, lp: u32) -> u64 { 2 * (LIT as u64 + (0x300u64 << (lc + lp))) }

impl Lzma {
    pub fn new() -> Lzma {
        Lzma { probs: Vec::new(), lc: 0, lp: 0, pb: 0, state: 0, reps: [0; 4], pending: 0, range: 0xffffffff, code: 0 }
    }
    /// Sets lc, lp and pb from the props byte. False when the byte is invalid.
    pub fn set_props(&mut self, b: u8) -> bool {
        if b >= 225 { return false; }
        let b = b as u32;
        self.lc = b % 9;
        self.lp = (b / 9) % 5;
        self.pb = b / 45;
        let n = LIT + (0x300usize << (self.lc + self.lp));
        if self.probs.len() != n { self.probs = vec![1024u16; n]; }
        true
    }
    pub fn reset_state(&mut self) {
        for p in self.probs.iter_mut() { *p = 1024; }
        self.state = 0;
        self.reps = [0; 4];
        self.pending = 0;
    }
    /// Starts the range decoder on `inp` (5 bytes). Returns the next input index.
    pub fn rc_init(&mut self, inp: &[u8]) -> Result<usize, XzError> {
        if inp.len() < 5 { return Err(XzError::Truncated); }
        if inp[0] != 0 { return Err(XzError::Corrupt("bad range coder start")); }
        self.code = u32::from_be_bytes([inp[1], inp[2], inp[3], inp[4]]);
        self.range = 0xffffffff;
        Ok(5)
    }
    pub fn rc_finished(&self) -> bool { self.code == 0 }
    pub fn has_pending(&self) -> bool { self.pending > 0 }

    /// Decodes into `d.buf` until `d.pos` reaches `limit` (at most `d.buf.len()`), the end marker, or an error.
    /// Returns the input index reached.
    pub fn decode(&mut self, d: &mut Dict, inp: &[u8], ip0: usize, limit: usize, eopm_ok: bool) -> Result<(usize, Status), XzError> {
        let lc = self.lc;
        let pb_mask = (1u32 << self.pb) - 1;
        let lp_mask = (1u32 << self.lp) - 1;
        let mut rc = Rc { range: self.range, code: self.code, ip: ip0 };
        let mut state = self.state;
        let mut rep0 = self.reps[0];
        let mut rep1 = self.reps[1];
        let mut rep2 = self.reps[2];
        let mut rep3 = self.reps[3];
        let mut pending = self.pending;
        let size = d.size;
        let start = d.pos;
        let full0 = d.full;
        let mut pos = d.pos;
        let mut proc = d.proc;
        let blen = d.buf.len();
        let limit = if limit > blen { blen } else { limit };
        let buf = &mut d.buf[..];
        let probs = &mut self.probs[..];
        let mut status = Status::Limit;

        if pending > 0 {
            let n = if pending < limit - pos { pending } else { limit - pos };
            copy_match(buf, pos, rep0 as usize, n);
            pos += n; proc = proc.wrapping_add(n as u32); pending -= n;
        }
        while pos < limit {
            let pos_state = (proc & pb_mask) as usize;
            if rc.bit(inp, probs, IS_MATCH + (state << 4) + pos_state) == 0 {
                let prev = if pos > 0 { buf[pos - 1] } else if full0 > 0 { buf[blen - 1] } else { 0 };
                let ls = (((proc & lp_mask) << lc) + ((prev as u32) >> (8 - lc))) as usize;
                let base = LIT + 0x300 * ls;
                let mut sym = 1usize;
                if state >= 7 {
                    let have = full0 + (pos - start);
                    if (rep0 as usize) >= have || (rep0 as usize) >= size { return Err(XzError::Corrupt("distance beyond the data so far")); }
                    let src = if pos > rep0 as usize { pos - rep0 as usize - 1 } else { pos + blen - rep0 as usize - 1 };
                    let mut mb = buf[src] as usize;
                    let mut offs = 0x100usize;
                    while sym < 0x100 {
                        mb <<= 1;
                        let mbit = mb & offs;
                        if rc.bit(inp, probs, base + offs + mbit + sym) == 0 { sym <<= 1; offs &= !mbit; } else { sym = (sym << 1) + 1; offs &= mbit; }
                    }
                } else {
                    for _ in 0..8 { sym = (sym << 1) | rc.bit(inp, probs, base + sym) as usize; }
                }
                buf[pos] = sym as u8;
                pos += 1;
                proc = proc.wrapping_add(1);
                state = if state < 4 { 0 } else if state < 10 { state - 3 } else { state - 6 };
                continue;
            }
            let len: usize;
            if rc.bit(inp, probs, IS_REP + state) == 0 {
                rep3 = rep2; rep2 = rep1; rep1 = rep0;
                len = rc.len(inp, probs, MATCH_LEN, pos_state);
                state = if state < 7 { 7 } else { 10 };
                let ls = if len - 2 < 3 { len - 2 } else { 3 };
                let slot = rc.tree(inp, probs, POS_SLOT + (ls << 6), 6);
                if slot < 4 {
                    rep0 = slot as u32;
                } else {
                    let nb = ((slot >> 1) - 1) as u32;
                    let mut dist = ((2 | (slot & 1)) as u32) << nb;
                    if slot < 14 {
                        dist = dist.wrapping_add(rc.rtree(inp, probs, SPEC + (dist as usize) - slot - 1, nb));
                    } else {
                        dist = dist.wrapping_add(rc.direct(inp, nb - 4) << 4);
                        dist = dist.wrapping_add(rc.rtree(inp, probs, ALIGN, 4));
                    }
                    rep0 = dist;
                    if dist == 0xffffffff {
                        if eopm_ok { status = Status::EndMarker; break; }
                        return Err(XzError::Corrupt("unexpected end marker"));
                    }
                }
            } else {
                if full0 + (pos - start) == 0 { return Err(XzError::Corrupt("repeated match with no data")); }
                if rc.bit(inp, probs, IS_REP_G0 + state) == 0 {
                    if rc.bit(inp, probs, IS_REP0_LONG + (state << 4) + pos_state) == 0 {
                        state = if state < 7 { 9 } else { 11 };
                        let have = full0 + (pos - start);
                        if (rep0 as usize) >= have || (rep0 as usize) >= size { return Err(XzError::Corrupt("distance beyond the data so far")); }
                        let src = if pos > rep0 as usize { pos - rep0 as usize - 1 } else { pos + blen - rep0 as usize - 1 };
                        buf[pos] = buf[src];
                        pos += 1;
                        proc = proc.wrapping_add(1);
                        continue;
                    }
                } else {
                    let dist: u32;
                    if rc.bit(inp, probs, IS_REP_G1 + state) == 0 {
                        dist = rep1;
                    } else {
                        if rc.bit(inp, probs, IS_REP_G2 + state) == 0 { dist = rep2; } else { dist = rep3; rep3 = rep2; }
                        rep2 = rep1;
                    }
                    rep1 = rep0;
                    rep0 = dist;
                }
                len = rc.len(inp, probs, REP_LEN, pos_state);
                state = if state < 7 { 8 } else { 11 };
            }
            let have = full0 + (pos - start);
            if (rep0 as usize) >= have || (rep0 as usize) >= size { return Err(XzError::Corrupt("distance beyond the data so far")); }
            let room = limit - pos;
            let n = if len < room { len } else { room };
            let src = if pos > rep0 as usize { pos - rep0 as usize - 1 } else { pos + blen - rep0 as usize - 1 };
            copy_from(buf, pos, src, rep0 as usize, n, blen);
            pos += n;
            proc = proc.wrapping_add(n as u32);
            pending = len - n;
        }
        rc.norm(inp);
        if rc.ip > inp.len() { return Err(XzError::Truncated); }
        self.range = rc.range;
        self.code = rc.code;
        self.state = state;
        self.reps = [rep0, rep1, rep2, rep3];
        self.pending = pending;
        d.add_full(pos - start);
        d.pos = pos;
        d.proc = proc;
        Ok((rc.ip, status))
    }
}

/// Copies `n` bytes from `dist + 1` bytes behind `pos`; used for a match cut short at the end of a chunk.
fn copy_match(buf: &mut [u8], pos: usize, dist: usize, n: usize) {
    let blen = buf.len();
    let src = if pos > dist { pos - dist - 1 } else { pos + blen - dist - 1 };
    copy_from(buf, pos, src, dist, n, blen);
}

#[inline(always)]
fn copy_from(buf: &mut [u8], pos: usize, src: usize, dist: usize, n: usize, blen: usize) {
    if src + n <= blen && dist + 1 >= n && src < pos {
        if n <= 32 {
            let mut i = 0usize;
            while i < n { buf[pos + i] = buf[src + i]; i += 1; }
        } else {
            buf.copy_within(src..src + n, pos);
        }
    } else if src < pos && dist + 1 < n && src + n <= blen {
        // overlapping run: the pattern of period dist + 1 repeats
        let mut i = 0usize;
        while i < n { buf[pos + i] = buf[src + i]; i += 1; }
    } else {
        let mut s = src;
        let mut i = 0usize;
        while i < n {
            buf[pos + i] = buf[s];
            s += 1;
            if s == blen { s = 0; }
            i += 1;
        }
    }
}

// ---- LZMA2

pub struct Lzma2 {
    pub lz: Lzma,
    pub dict: Dict,
    need_dict_reset: bool,
    need_props: bool,
}

pub fn lzma2_dict_size(b: u8) -> Option<u64> {
    if b > 40 { return None; }
    if b == 40 { return Some(0xffffffff); }
    let b = b as u32;
    Some(((2 | (b & 1)) as u64) << (b / 2 + 11))
}

impl Lzma2 {
    pub fn new(dict_size: usize) -> Lzma2 {
        Lzma2 { lz: Lzma::new(), dict: Dict::new(dict_size), need_dict_reset: true, need_props: true }
    }

    /// Decodes a whole LZMA2 stream (up to and including its end byte) from `inp` into `sink`.
    pub fn decode_stream(&mut self, inp: &mut Input, sink: &mut dyn Sink) -> Result<(), XzError> {
        loop {
            let n = inp.fill(1);
            if n < 1 { return Err(XzError::Truncated); }
            let ctrl = inp.data()[0];
            if ctrl == 0 {
                inp.consume(1);
                return self.dict.flush(sink);
            }
            if ctrl == 1 || ctrl >= 0xe0 {
                self.need_dict_reset = false;
                self.dict.flush(sink)?;
                self.dict.reset();
                if ctrl == 1 { self.need_props = true; }
            } else if self.need_dict_reset {
                return Err(XzError::Corrupt("LZMA2 stream does not start with a dictionary reset"));
            }
            if ctrl >= 0x80 {
                let n = inp.fill(6);
                if n < 6 { return Err(XzError::Truncated); }
                let h = inp.data();
                let usize_ = ((((ctrl & 0x1f) as usize) << 16) | ((h[1] as usize) << 8) | h[2] as usize) + 1;
                let csize = (((h[3] as usize) << 8) | h[4] as usize) + 1;
                let mut hl = 5usize;
                if ctrl >= 0xc0 {
                    let pb = h[5];
                    hl = 6;
                    if !self.lz.set_props(pb) { return Err(XzError::Corrupt("bad LZMA properties")); }
                    if self.lz.lc + self.lz.lp > 4 { return Err(XzError::Corrupt("lc + lp is more than 4 in LZMA2")); }
                    self.need_props = false;
                } else if self.need_props {
                    return Err(XzError::Corrupt("LZMA2 chunk without properties"));
                }
                if ctrl >= 0xa0 { self.lz.reset_state(); }
                let n = inp.fill(hl + csize);
                if n < hl + csize { return Err(XzError::Truncated); }
                self.lzma_chunk(inp, hl, usize_, csize, sink)?;
                inp.consume(hl + csize);
            } else {
                if ctrl > 2 { return Err(XzError::Corrupt("bad LZMA2 control byte")); }
                let n = inp.fill(3);
                if n < 3 { return Err(XzError::Truncated); }
                let h = inp.data();
                let len = (((h[1] as usize) << 8) | h[2] as usize) + 1;
                let n = inp.fill(3 + len);
                if n < 3 + len { return Err(XzError::Truncated); }
                let data = &inp.data()[3..3 + len];
                let mut done = 0usize;
                while done < len {
                    self.dict.make_room(sink)?;
                    let room = self.dict.buf.len() - self.dict.pos;
                    let k = if len - done < room { len - done } else { room };
                    let p = self.dict.pos;
                    self.dict.buf[p..p + k].copy_from_slice(&data[done..done + k]);
                    self.dict.pos += k;
                    self.dict.proc = self.dict.proc.wrapping_add(k as u32);
                    self.dict.add_full(k);
                    done += k;
                }
                self.dict.flush(sink)?;
                inp.consume(3 + len);
            }
        }
    }

    fn lzma_chunk(&mut self, inp: &Input, hl: usize, usize_: usize, csize: usize, sink: &mut dyn Sink) -> Result<(), XzError> {
        let chunk = &inp.data()[hl..hl + csize];
        let mut ip = self.lz.rc_init(chunk)?;
        let mut left = usize_;
        while left > 0 {
            self.dict.make_room(sink)?;
            let room = self.dict.buf.len() - self.dict.pos;
            let k = if left < room { left } else { room };
            let lim = self.dict.pos + k;
            let before = self.dict.pos;
            let (nip, _st) = match self.lz.decode(&mut self.dict, chunk, ip, lim, false) {
                Ok(r) => r,
                Err(e) => return Err(e),
            };
            ip = nip;
            left -= self.dict.pos - before;
        }
        if self.lz.has_pending() || ip != csize || !self.lz.rc_finished() {
            return Err(XzError::Corrupt("LZMA2 chunk does not end where it should"));
        }
        self.dict.flush(sink)
    }
}

// ---- LZMA1 (.lzma "alone" files): header of 13 bytes, then a raw LZMA stream

pub struct AloneHeader { pub props: u8, pub dict: u32, pub size: u64 }

pub fn parse_alone_header(h: &[u8]) -> Option<AloneHeader> {
    if h.len() < 13 { return None; }
    if h[0] >= 225 { return None; }
    let dict = u32::from_le_bytes([h[1], h[2], h[3], h[4]]);
    let size = u64::from_le_bytes([h[5], h[6], h[7], h[8], h[9], h[10], h[11], h[12]]);
    Some(AloneHeader { props: h[0], dict, size })
}

/// Decodes a raw LZMA stream held whole in `data`. `size` is the uncompressed size or u64::MAX when unknown (end marker).
/// Returns the number of input bytes used.
pub fn decode_lzma1(data: &[u8], props: u8, dict_size: usize, size: u64, sink: &mut dyn Sink) -> Result<usize, XzError> {
    let mut lz = Lzma::new();
    if !lz.set_props(props) { return Err(XzError::Corrupt("bad LZMA properties")); }
    let mut dict = Dict::new(dict_size);
    let mut ip = lz.rc_init(data)?;
    let mut left = size;
    let known = size != u64::MAX;
    loop {
        if known && left == 0 { break; }
        dict.make_room(sink)?;
        let room = dict.buf.len() - dict.pos;
        let k = if known && (left as u128) < room as u128 { left as usize } else { room };
        let lim = dict.pos + k;
        let before = dict.pos;
        let (nip, st) = lz.decode(&mut dict, data, ip, lim, true)?;
        ip = nip;
        if known { left -= (dict.pos - before) as u64; }
        if let Status::EndMarker = st {
            if known && left != 0 { return Err(XzError::Corrupt("end marker before the declared size")); }
            break;
        }
    }
    if known && !lz.rc_finished() {
        // the declared size is reached: only an end marker may follow
        dict.make_room(sink)?;
        let lim = dict.pos + 1;
        let (nip, st) = lz.decode(&mut dict, data, ip, lim, true)?;
        ip = nip;
        match st { Status::EndMarker => {}, _ => return Err(XzError::Corrupt("data after the declared size")) }
    }
    if ip > data.len() { return Err(XzError::Truncated); }
    if !lz.rc_finished() { return Err(XzError::Corrupt("LZMA stream does not end cleanly")); }
    dict.flush(sink)?;
    Ok(ip)
}
