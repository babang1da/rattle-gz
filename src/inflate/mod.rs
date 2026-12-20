// Streaming DEFLATE (RFC 1951) decoder and the gzip wrapper (RFC 1952), for tar.gz and zip.
// This is this project's own decoder, written for bounded memory (a 32 KiB window plus a flush buffer).
// It is not the verified zlib example of Rattle that the `gz` tool uses: see docs/ARCHITECTURE.md.
use crate::xz::check::Crc32Tab;
use crate::xz::{Input, Sink, XzError};

const WIN: usize = 32768;
const OUTBUF: usize = 1 << 18;
const FAST: u32 = 10;

const LBASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEXT: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DBASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DEXT: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

/// A canonical Huffman code: a table for codes up to FAST bits, counts and symbols for the longer ones.
struct Huff {
    fast: Vec<u16>, // (symbol << 4) | length, 0 = longer than FAST bits (or invalid)
    count: [u16; 16],
    symbol: Vec<u16>,
}

impl Huff {
    fn new() -> Huff { Huff { fast: vec![0u16; 1 << FAST], count: [0; 16], symbol: Vec::new() } }
    /// Builds from code lengths. Fails when the code is over-subscribed; an incomplete code is allowed
    /// (RFC 1951 allows it for a single distance code) and its unused codes fail to decode.
    fn build(&mut self, lens: &[u8]) -> bool {
        let mut count = [0u16; 16];
        for &l in lens { count[l as usize] += 1; }
        count[0] = 0;
        let mut left: i32 = 1;
        for l in 1..16usize {
            left <<= 1;
            left -= count[l] as i32;
            if left < 0 { return false; }
        }
        let mut offs = [0u16; 16];
        for l in 1..15usize { offs[l + 1] = offs[l] + count[l]; }
        self.symbol.clear();
        self.symbol.resize(lens.len(), 0);
        for (s, &l) in lens.iter().enumerate() {
            if l != 0 { self.symbol[offs[l as usize] as usize] = s as u16; offs[l as usize] += 1; }
        }
        self.count = count;
        for e in self.fast.iter_mut() { *e = 0; }
        // fill the fast table from the canonical codes
        let mut code = 0u32;
        let mut idx = 0usize;
        for l in 1..=FAST as usize {
            for _ in 0..count[l] {
                let sym = self.symbol[idx];
                idx += 1;
                // the code is read least significant bit first, so reverse it
                let mut r = 0u32;
                for b in 0..l { if code & (1 << b) != 0 { r |= 1 << (l - 1 - b); } }
                let mut k = r as usize;
                while k < (1usize << FAST) { self.fast[k] = (sym << 4) | l as u16; k += 1usize << l; }
                code += 1;
            }
            code <<= 1;
        }
        true
    }
}

enum St { Header, Stored(usize), Codes, Done }

pub struct Inflater {
    acc: u64,
    nbits: u32,
    st: St,
    last: bool,
    lit: Huff,
    dist: Huff,
    buf: Vec<u8>,
    pos: usize,
    flushed: usize,
    total: u64,
}

impl Inflater {
    pub fn new() -> Inflater {
        Inflater { acc: 0, nbits: 0, st: St::Header, last: false, lit: Huff::new(), dist: Huff::new(), buf: vec![0u8; WIN + OUTBUF + 300], pos: 0, flushed: 0, total: 0 }
    }
    pub fn total_out(&self) -> u64 { self.total }

    fn flush(&mut self, sink: &mut dyn Sink) -> Result<(), XzError> {
        if self.pos > self.flushed {
            sink.write(&self.buf[self.flushed..self.pos])?;
            self.total += (self.pos - self.flushed) as u64;
            self.flushed = self.pos;
        }
        Ok(())
    }
    /// Keeps the last WIN bytes at the front of the buffer. Only called after a flush.
    fn slide(&mut self) {
        if self.pos > WIN {
            let from = self.pos - WIN;
            self.buf.copy_within(from..self.pos, 0);
            self.pos = WIN;
            self.flushed = WIN;
        }
    }

    /// Decodes one DEFLATE stream from `inp` into `sink`. Afterwards `inp` is positioned at the first byte after it.
    pub fn run(&mut self, inp: &mut Input, sink: &mut dyn Sink) -> Result<(), XzError> {
        self.acc = 0; self.nbits = 0; self.st = St::Header; self.last = false;
        self.pos = 0; self.flushed = 0;
        loop {
            match self.st {
                St::Done => break,
                St::Header => {
                    let avail = inp.fill(4096);
                    let d = inp.data();
                    let (used, res) = self.header(&d[..avail]);
                    // header() reports how many bytes it took into the bit buffer
                    inp.consume(used);
                    res?;
                }
                St::Stored(n) => {
                    // whole bytes still in the bit buffer come first
                    let mut left = n;
                    while left > 0 && self.nbits >= 8 {
                        self.room(sink)?;
                        self.buf[self.pos] = (self.acc & 0xff) as u8;
                        self.pos += 1;
                        self.acc >>= 8; self.nbits -= 8; left -= 1;
                    }
                    while left > 0 {
                        let avail = inp.fill(1);
                        if avail == 0 { return Err(XzError::Truncated); }
                        let k = if avail < left { avail } else { left };
                        let mut done = 0usize;
                        while done < k {
                            self.room(sink)?;
                            let space = self.buf.len() - 300 - self.pos;
                            let m = if k - done < space { k - done } else { space };
                            let p = self.pos;
                            self.buf[p..p + m].copy_from_slice(&inp.data()[done..done + m]);
                            self.pos += m;
                            done += m;
                        }
                        inp.consume(k);
                        left -= k;
                    }
                    self.st = if self.last { St::Done } else { St::Header };
                }
                St::Codes => {
                    let avail = inp.fill(1 << 16);
                    let used = {
                        let d = inp.data();
                        self.codes(&d[..avail], avail < (1 << 16), sink)?
                    };
                    inp.consume(used);
                    if let St::Codes = self.st {
                        if avail == 0 { return Err(XzError::Truncated); }
                    }
                }
            }
        }
        // give back whole bytes that were prefetched into the bit buffer
        let back = (self.nbits / 8) as usize;
        inp.unconsume(back);
        self.acc = 0; self.nbits = 0;
        self.flush(sink)
    }

    fn room(&mut self, sink: &mut dyn Sink) -> Result<(), XzError> {
        if self.pos >= self.buf.len() - 300 {
            self.flush(sink)?;
            self.slide();
        }
        Ok(())
    }

    fn need(&mut self, d: &[u8], used: &mut usize, n: u32) -> bool {
        while self.nbits < n {
            if *used >= d.len() { return false; }
            self.acc |= (d[*used] as u64) << self.nbits;
            *used += 1;
            self.nbits += 8;
        }
        true
    }

    fn take(&mut self, n: u32) -> u32 {
        let v = (self.acc & ((1u64 << n) - 1)) as u32;
        self.acc >>= n;
        self.nbits -= n;
        v
    }

    /// Reads a block header from `d`. Returns the bytes taken and the result; on a short input nothing is lost
    /// because the caller supplied at least 4096 bytes unless the input ended.
    fn header(&mut self, d: &[u8]) -> (usize, Result<(), XzError>) {
        let mut used = 0usize;
        macro_rules! bits { ($n:expr) => {{ if !self.need(d, &mut used, $n) { return (used, Err(XzError::Truncated)); } self.take($n) }}; }
        let fin = bits!(1);
        let typ = bits!(2);
        self.last = fin == 1;
        match typ {
            0 => {
                let drop = self.nbits % 8;
                self.take(drop);
                let len = bits!(16);
                let nlen = bits!(16);
                if len != (!nlen & 0xffff) { return (used, Err(XzError::Corrupt("stored block length check"))); }
                self.st = St::Stored(len as usize);
            }
            1 => {
                let mut l = [0u8; 288];
                for i in 0..144 { l[i] = 8; }
                for i in 144..256 { l[i] = 9; }
                for i in 256..280 { l[i] = 7; }
                for i in 280..288 { l[i] = 8; }
                self.lit.build(&l);
                self.dist.build(&[5u8; 30]);
                self.st = St::Codes;
            }
            2 => {
                let hlit = bits!(5) as usize + 257;
                let hdist = bits!(5) as usize + 1;
                let hclen = bits!(4) as usize + 4;
                if hlit > 286 || hdist > 30 { return (used, Err(XzError::Corrupt("too many codes"))); }
                const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
                let mut cl = [0u8; 19];
                for i in 0..hclen { cl[ORDER[i]] = bits!(3) as u8; }
                let mut ch = Huff::new();
                if !ch.build(&cl) { return (used, Err(XzError::Corrupt("bad code length code"))); }
                let mut lens = [0u8; 320];
                let mut i = 0usize;
                while i < hlit + hdist {
                    // decode one code length symbol
                    if !self.need(d, &mut used, 7) {
                        // near the end of the input: try with what is there
                    }
                    let sym = match self.decode_sym(&ch, d, &mut used) { Some(s) => s, None => return (used, Err(XzError::Corrupt("bad code length"))) };
                    if sym < 16 { lens[i] = sym as u8; i += 1; }
                    else {
                        let (prev, rep) = if sym == 16 {
                            if i == 0 { return (used, Err(XzError::Corrupt("repeat with no previous length"))); }
                            (lens[i - 1], 3 + bits!(2) as usize)
                        } else if sym == 17 { (0u8, 3 + bits!(3) as usize) } else { (0u8, 11 + bits!(7) as usize) };
                        if i + rep > hlit + hdist { return (used, Err(XzError::Corrupt("too many code lengths"))); }
                        for _ in 0..rep { lens[i] = prev; i += 1; }
                    }
                }
                if lens[256] == 0 { return (used, Err(XzError::Corrupt("no end-of-block code"))); }
                if !self.lit.build(&lens[..hlit]) { return (used, Err(XzError::Corrupt("bad literal/length code"))); }
                if !self.dist.build(&lens[hlit..hlit + hdist]) { return (used, Err(XzError::Corrupt("bad distance code"))); }
                self.st = St::Codes;
            }
            _ => return (used, Err(XzError::Corrupt("bad block type"))),
        }
        (used, Ok(()))
    }

    /// Decodes one symbol with a code, bit by bit through the bit buffer (used for the code length code).
    fn decode_sym(&mut self, h: &Huff, d: &[u8], used: &mut usize) -> Option<u16> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0i32;
        for l in 1..16usize {
            if !self.need(d, used, 1) { return None; }
            code |= self.take(1) as i32;
            let c = h.count[l] as i32;
            if code - c < first { return Some(h.symbol[(index + (code - first)) as usize]); }
            index += c;
            first += c;
            first <<= 1;
            code <<= 1;
        }
        None
    }

    /// Decodes symbols from `d` until the block ends or the input runs low. Returns the bytes taken.
    fn codes(&mut self, d: &[u8], at_end: bool, sink: &mut dyn Sink) -> Result<usize, XzError> {
        let mut used = 0usize;
        let mut pos = self.pos;
        let lim = self.buf.len() - 300;
        let mut acc = self.acc;
        let mut nbits = self.nbits;
        let n = d.len();
        let mut result: Result<(), XzError> = Ok(());
        loop {
            if pos >= lim {
                self.pos = pos;
                self.flush(sink)?;
                self.slide();
                pos = self.pos;
            }
            // refill: keep at least 56 bits when there is input
            while nbits <= 56 && used < n { acc |= (d[used] as u64) << nbits; used += 1; nbits += 8; }
            if nbits < 48 && !at_end { break; } // need more input before a worst-case symbol
            let e = self.lit.fast[(acc & ((1u64 << FAST) - 1)) as usize];
            let sym: usize;
            let l: u32;
            if e != 0 {
                sym = (e >> 4) as usize;
                l = (e & 15) as u32;
            } else {
                // slow path: canonical decode bit by bit
                let mut code = 0i32; let mut first = 0i32; let mut index = 0i32; let mut got = 0usize; let mut len = 0u32;
                let mut found = false;
                for k in 1..16usize {
                    if (k as u32) > nbits { break; }
                    code |= ((acc >> (k - 1)) & 1) as i32;
                    let c = self.lit.count[k] as i32;
                    if code - c < first { got = self.lit.symbol[(index + (code - first)) as usize] as usize; len = k as u32; found = true; break; }
                    index += c; first += c; first <<= 1; code <<= 1;
                }
                if !found {
                    if nbits < 15 { result = Err(XzError::Truncated); } else { result = Err(XzError::Corrupt("bad literal/length code")); }
                    break;
                }
                sym = got; l = len;
            }
            if l > nbits { result = Err(XzError::Truncated); break; }
            acc >>= l; nbits -= l;
            if sym < 256 { self.buf[pos] = sym as u8; pos += 1; continue; }
            if sym == 256 { self.st = if self.last { St::Done } else { St::Header }; break; }
            let li = sym - 257;
            if li >= 29 { result = Err(XzError::Corrupt("bad length symbol")); break; }
            let eb = LEXT[li] as u32;
            if eb > nbits { result = Err(XzError::Truncated); break; }
            let len = LBASE[li] as usize + (acc & ((1u64 << eb) - 1)) as usize;
            acc >>= eb; nbits -= eb;
            // distance
            let de = self.dist.fast[(acc & ((1u64 << FAST) - 1)) as usize];
            let ds: usize;
            let dl: u32;
            if de != 0 { ds = (de >> 4) as usize; dl = (de & 15) as u32; }
            else {
                let mut code = 0i32; let mut first = 0i32; let mut index = 0i32; let mut got = 0usize; let mut ln = 0u32; let mut found = false;
                for k in 1..16usize {
                    if (k as u32) > nbits { break; }
                    code |= ((acc >> (k - 1)) & 1) as i32;
                    let c = self.dist.count[k] as i32;
                    if code - c < first { got = self.dist.symbol[(index + (code - first)) as usize] as usize; ln = k as u32; found = true; break; }
                    index += c; first += c; first <<= 1; code <<= 1;
                }
                if !found { result = Err(if nbits < 15 { XzError::Truncated } else { XzError::Corrupt("bad distance code") }); break; }
                ds = got; dl = ln;
            }
            if dl > nbits { result = Err(XzError::Truncated); break; }
            acc >>= dl; nbits -= dl;
            if ds >= 30 { result = Err(XzError::Corrupt("bad distance symbol")); break; }
            let db = DEXT[ds] as u32;
            if db > nbits { result = Err(XzError::Truncated); break; }
            let dist = DBASE[ds] as usize + (acc & ((1u64 << db) - 1)) as usize;
            acc >>= db; nbits -= db;
            // the window is everything before `pos` in the buffer, plus what has been flushed before the first slide
            if dist > pos || dist > WIN { result = Err(XzError::Corrupt("distance too far back")); break; }
            let src = pos - dist;
            if dist >= len { self.buf.copy_within(src..src + len, pos); }
            else { let mut i = 0usize; while i < len { self.buf[pos + i] = self.buf[src + i]; i += 1; } }
            pos += len;
        }
        // hand back what the bit buffer holds beyond what a stop needs: it stays in acc/nbits
        self.pos = pos;
        self.acc = acc;
        self.nbits = nbits;
        result?;
        Ok(used)
    }
}

// ---- gzip

pub struct GzReport { pub members: u64, pub out_bytes: u64 }

struct CrcSink<'a> { crc: &'a Crc32Tab, c: u32, n: u64, max: u64, base: u64, inner: &'a mut dyn Sink }
impl<'a> Sink for CrcSink<'a> {
    fn write(&mut self, d: &[u8]) -> Result<(), XzError> {
        self.c = self.crc.update(self.c, d);
        self.n += d.len() as u64;
        if self.max != 0 && self.base + self.n > self.max { return Err(XzError::OutputLimit); }
        self.inner.write(d)
    }
}

/// Decodes a gzip file (all members) into `sink`. `max_out` of 0 means no limit.
pub fn decode_gzip(inp: &mut Input, sink: &mut dyn Sink, max_out: u64) -> Result<GzReport, XzError> {
    let crc = Crc32Tab::new();
    let mut inf = Inflater::new();
    let mut rep = GzReport { members: 0, out_bytes: 0 };
    loop {
        let n = inp.fill(10);
        if n == 0 && rep.members > 0 { break; }
        if n < 10 { return Err(if n >= 2 && inp.data()[..2] == [0x1f, 0x8b] { XzError::Truncated } else { XzError::Format }); }
        let h: Vec<u8> = inp.data()[..10].to_vec();
        if h[0] != 0x1f || h[1] != 0x8b {
            if rep.members > 0 && h[..4].iter().all(|b| *b == 0) { break; } // trailing zeros are tolerated
            return Err(if rep.members > 0 { XzError::Corrupt("trailing garbage after the gzip data") } else { XzError::Format });
        }
        if h[2] != 8 { return Err(XzError::Unsupported("gzip method")); }
        let flg = h[3];
        if flg & 0xe0 != 0 { return Err(XzError::Unsupported("gzip flags")); }
        inp.consume(10);
        if flg & 4 != 0 {
            if inp.fill(2) < 2 { return Err(XzError::Truncated); }
            let xl = u16::from_le_bytes([inp.data()[0], inp.data()[1]]) as usize;
            if inp.fill(2 + xl) < 2 + xl { return Err(XzError::Truncated); }
            inp.consume(2 + xl);
        }
        for bit in [8u8, 16u8] {
            if flg & bit != 0 {
                loop {
                    if inp.fill(1) < 1 { return Err(XzError::Truncated); }
                    let b = inp.data()[0];
                    inp.consume(1);
                    if b == 0 { break; }
                }
            }
        }
        if flg & 2 != 0 {
            if inp.fill(2) < 2 { return Err(XzError::Truncated); }
            inp.consume(2);
        }
        let mut cs = CrcSink { crc: &crc, c: 0, n: 0, max: max_out, base: rep.out_bytes, inner: sink };
        inf.run(inp, &mut cs)?;
        let (c, nn) = (cs.c, cs.n);
        if inp.fill(8) < 8 { return Err(XzError::Truncated); }
        let t = inp.data();
        let want = u32::from_le_bytes([t[0], t[1], t[2], t[3]]);
        let isize_ = u32::from_le_bytes([t[4], t[5], t[6], t[7]]);
        if want != c { return Err(XzError::Corrupt("gzip CRC32 mismatch")); }
        if isize_ != (nn & 0xffffffff) as u32 { return Err(XzError::Corrupt("gzip length mismatch")); }
        inp.consume(8);
        rep.members += 1;
        rep.out_bytes += nn;
    }
    sink.finish()?;
    Ok(rep)
}
