// The entropy coders of Zstandard (RFC 8878): the backward bit reader, FSE tables and Huffman tables.
// Every buffer handed to a function here is padded: it extends at least 8 bytes past the `end` it is given, so that
// an 8-byte load at any position inside the stream stays inside the buffer.
use crate::xz::XzError;

pub type E = XzError;

fn bad<T>(why: &'static str) -> Result<T, E> { Err(XzError::Corrupt(why)) }

#[inline(always)]
pub fn load64(d: &[u8], i: usize) -> u64 {
    let s = &d[i..i + 8];
    u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]])
}

/// A bit stream read from its end towards its start, as every Zstandard entropy stream is.
/// `pos` is the absolute index of the next bit to read (bits below it are unread), `lo` the index of the first bit.
pub struct Rev<'a> {
    pub d: &'a [u8],
    pub pos: usize,
    pub lo: usize,
    pub over: bool, // more bits were asked for than the stream had
}

impl<'a> Rev<'a> {
    /// The stream is `d[start..end]`; its last byte holds a 1 bit that marks the end.
    pub fn new(d: &'a [u8], start: usize, end: usize) -> Result<Rev<'a>, E> {
        if end <= start || end + 8 > d.len() { return bad("empty bit stream"); }
        let last = d[end - 1];
        if last == 0 { return bad("bit stream end mark missing"); }
        let pos = (end - 1) * 8 + 7 - last.leading_zeros() as usize;
        Ok(Rev { d, pos, lo: start * 8, over: false })
    }
    #[inline(always)]
    pub fn read(&mut self, n: u32) -> u64 {
        let avail = self.pos - self.lo;
        if avail >= n as usize {
            self.pos -= n as usize;
            (load64(self.d, self.pos >> 3) >> (self.pos & 7)) & ((1u64 << n) - 1)
        } else {
            self.read_tail(n)
        }
    }
    #[cold]
    fn read_tail(&mut self, n: u32) -> u64 {
        let avail = self.pos - self.lo;
        self.over = true;
        let v = if avail > 0 { (load64(self.d, self.lo >> 3) >> (self.lo & 7)) & ((1u64 << avail) - 1) } else { 0 };
        self.pos = self.lo;
        v << (n as usize - avail)
    }
    pub fn done(&self) -> bool { self.pos == self.lo && !self.over }
}

// ---------------------------------------------------------------- FSE

#[derive(Clone, Copy)]
pub struct Ent { pub next: u16, pub nb: u8, pub sym: u8 }

/// Reads an FSE table description (normalized counts) from `d[..end]`. Returns (accuracy log, symbols, bytes used).
pub fn read_norm(d: &[u8], end: usize, max_sym: usize, max_al: u32, norm: &mut [i16; 256]) -> Result<(u32, usize, usize), E> {
    if end == 0 { return Err(XzError::Truncated); }
    if d.len() < end + 8 { return bad("internal: unpadded buffer"); }
    let al = ((d[0] & 15) as u32) + 5;
    if al > max_al { return bad("FSE accuracy log too large"); }
    let mut bp: usize = 4;
    let mut remaining: i32 = (1i32 << al) + 1;
    let mut threshold: i32 = 1i32 << al;
    let mut nbbits: u32 = al + 1;
    let mut sym = 0usize;
    for k in 0..256 { norm[k] = 0; }
    while remaining > 1 {
        if sym > max_sym { return bad("FSE table has too many symbols"); }
        if (bp >> 3) > end { return Err(XzError::Truncated); }
        let v = ((load64(d, bp >> 3) >> (bp & 7)) & ((1u64 << nbbits) - 1)) as i32;
        let max = (2 * threshold - 1) - remaining;
        let count: i32;
        if (v & (threshold - 1)) < max {
            count = v & (threshold - 1);
            bp += nbbits as usize - 1;
        } else {
            count = if v >= threshold { v - max } else { v };
            bp += nbbits as usize;
        }
        let count = count - 1;
        remaining -= if count < 0 { -count } else { count };
        if remaining < 1 { return bad("FSE counts exceed the table"); }
        norm[sym] = count as i16;
        sym += 1;
        if count == 0 {
            loop {
                if (bp >> 3) > end { return Err(XzError::Truncated); }
                let r = ((load64(d, bp >> 3) >> (bp & 7)) & 3) as usize;
                bp += 2;
                sym += r;
                if sym > max_sym + 1 { return bad("FSE table has too many symbols"); }
                if r != 3 { break; }
            }
        }
        while remaining < threshold { nbbits -= 1; threshold >>= 1; }
    }
    if remaining != 1 { return bad("FSE counts do not add up"); }
    let used = (bp + 7) >> 3;
    if used > end { return Err(XzError::Truncated); }
    Ok((al, sym, used))
}

fn ilog2(x: u32) -> u32 { 31 - x.leading_zeros() }

/// Builds the decoding table of a normalized distribution.
pub fn build_fse(norm: &[i16; 256], nsym: usize, al: u32, tab: &mut Vec<Ent>) -> Result<(), E> {
    let size = 1usize << al;
    tab.clear();
    tab.resize(size, Ent { next: 0, nb: 0, sym: 0 });
    let mut sn = [0u32; 256];
    let mut high = size;
    for s in 0..nsym {
        if norm[s] == -1 {
            if high == 0 { return bad("FSE table overfull"); }
            high -= 1;
            tab[high].sym = s as u8;
            sn[s] = 1;
        } else if norm[s] >= 0 {
            sn[s] = norm[s] as u32;
        } else { return bad("FSE count"); }
    }
    let step = (size >> 1) + (size >> 3) + 3;
    let mask = size - 1;
    let mut pos = 0usize;
    for s in 0..nsym {
        if norm[s] > 0 {
            for _ in 0..norm[s] {
                tab[pos].sym = s as u8;
                pos = (pos + step) & mask;
                while pos >= high { pos = (pos + step) & mask; }
            }
        }
    }
    if pos != 0 { return bad("FSE table spread"); }
    for u in 0..size {
        let s = tab[u].sym as usize;
        let ns = sn[s];
        sn[s] = ns + 1;
        if ns == 0 { return bad("FSE state"); }
        let nb = al - ilog2(ns);
        tab[u].nb = nb as u8;
        let nx = ((ns << nb) as usize).wrapping_sub(size);
        if nx >= size { return bad("FSE state"); }
        tab[u].next = nx as u16;
    }
    Ok(())
}

// ---------------------------------------------------------------- Huffman

#[derive(Clone)]
pub struct Huf { pub tab: Vec<u16>, pub maxbits: u32 }

impl Huf {
    pub fn new() -> Huf { Huf { tab: Vec::new(), maxbits: 0 } }
}

/// Reads a Huffman tree description from `d[..end]` and builds the decoding table. Returns the bytes used.
pub fn read_huf(d: &[u8], end: usize, huf: &mut Huf) -> Result<usize, E> {
    if end < 1 { return Err(XzError::Truncated); }
    if d.len() < end + 8 { return bad("internal: unpadded buffer"); }
    let hb = d[0] as usize;
    let mut w = [0u8; 256];
    let nw: usize;
    let used: usize;
    if hb >= 128 {
        nw = hb - 127;
        let nbytes = (nw + 1) / 2;
        if 1 + nbytes > end { return Err(XzError::Truncated); }
        for i in 0..nw {
            let b = d[1 + i / 2];
            w[i] = if i & 1 == 0 { b >> 4 } else { b & 15 };
        }
        used = 1 + nbytes;
    } else {
        if hb == 0 { return bad("empty Huffman weights"); }
        if 1 + hb > end { return Err(XzError::Truncated); }
        let ds = &d[1..];
        let mut norm = [0i16; 256];
        let (al, nsym, hused) = read_norm(ds, hb, 11, 6, &mut norm)?;
        let mut tab: Vec<Ent> = Vec::new();
        build_fse(&norm, nsym, al, &mut tab)?;
        let mut rev = Rev::new(ds, hused, hb)?;
        let mut s1 = rev.read(al) as usize;
        let mut s2 = rev.read(al) as usize;
        if rev.over { return Err(XzError::Truncated); }
        let mut n = 0usize;
        loop {
            if n > 253 { return bad("too many Huffman weights"); }
            let e = tab[s1];
            w[n] = e.sym;
            n += 1;
            s1 = e.next as usize + rev.read(e.nb as u32) as usize;
            if rev.over { w[n] = tab[s2].sym; n += 1; break; }
            let e = tab[s2];
            w[n] = e.sym;
            n += 1;
            s2 = e.next as usize + rev.read(e.nb as u32) as usize;
            if rev.over { w[n] = tab[s1].sym; n += 1; break; }
        }
        nw = n;
        used = 1 + hb;
    }
    // the last weight is implied: the weights must add up to a power of two
    let mut sum: u32 = 0;
    for i in 0..nw {
        if w[i] > 11 { return bad("Huffman weight too large"); }
        if w[i] > 0 { sum += 1u32 << (w[i] - 1); }
    }
    if sum == 0 { return bad("Huffman weights are all zero"); }
    let maxbits = ilog2(sum) + 1;
    if maxbits > 11 { return bad("Huffman code too long"); }
    let rest = (1u32 << maxbits) - sum;
    if rest == 0 || rest & (rest - 1) != 0 { return bad("Huffman weights do not complete the code"); }
    w[nw] = (ilog2(rest) + 1) as u8;
    let ns = nw + 1;
    let size = 1usize << maxbits;
    huf.tab.clear();
    huf.tab.resize(size, 0);
    huf.maxbits = maxbits;
    let mut pos = 0usize;
    for wt in 1..=maxbits as usize {
        let len = 1usize << (wt - 1);
        let nb = maxbits as usize + 1 - wt;
        for s in 0..ns {
            if w[s] as usize == wt {
                let e = (s as u16) | ((nb as u16) << 8);
                for k in 0..len { huf.tab[pos + k] = e; }
                pos += len;
            }
        }
    }
    if pos != size { return bad("Huffman table fill"); }
    Ok(used)
}

/// Decodes the rest of one stream: symbols `i..out.len()`, the next bit to read being `pos`. The stream must be used up exactly.
fn huf_finish(huf: &Huf, d: &[u8], lo: usize, mut pos: usize, out: &mut [u8], mut i: usize) -> Result<(), E> {
    let mb = huf.maxbits as usize;
    let tab = &huf.tab[..];
    let mask = (1usize << mb) - 1;
    let n = out.len();
    while i < n && pos >= lo + mb {
        let p = pos - mb;
        let idx = ((load64(d, p >> 3) >> (p & 7)) as usize) & mask;
        let e = tab[idx];
        out[i] = e as u8;
        pos -= (e >> 8) as usize;
        i += 1;
    }
    while i < n {
        // fewer than maxbits bits left: the missing low bits read as zero
        let avail = pos - lo;
        let idx = if avail == 0 { 0usize } else { (((load64(d, lo >> 3) >> (lo & 7)) & ((1u64 << avail) - 1)) as usize) << (mb - avail) };
        let e = tab[idx & mask];
        let nb = (e >> 8) as usize;
        if nb > avail { return bad("Huffman stream overrun"); }
        out[i] = e as u8;
        pos -= nb;
        i += 1;
    }
    if pos != lo { return bad("Huffman stream not fully used"); }
    Ok(())
}

/// Decodes `out.len()` symbols from the stream `d[start..end]`. The stream must be used up exactly.
pub fn huf_stream(huf: &Huf, d: &[u8], start: usize, end: usize, out: &mut [u8]) -> Result<(), E> {
    let rev = Rev::new(d, start, end)?;
    huf_finish(huf, d, rev.lo, rev.pos, out, 0)
}

/// Decodes the four streams `d[b[0]..b[1]]` ... `d[b[3]..b[4]]` of a literals section, one symbol of each in turn, which
/// lets the processor work on four independent chains at once.
pub fn huf_streams4(huf: &Huf, d: &[u8], b: [usize; 5], o1: &mut [u8], o2: &mut [u8], o3: &mut [u8], o4: &mut [u8]) -> Result<(), E> {
    let r0 = Rev::new(d, b[0], b[1])?;
    let r1 = Rev::new(d, b[1], b[2])?;
    let r2 = Rev::new(d, b[2], b[3])?;
    let r3 = Rev::new(d, b[3], b[4])?;
    let (mut p0, mut p1, mut p2, mut p3) = (r0.pos, r1.pos, r2.pos, r3.pos);
    let (l0, l1, l2, l3) = (r0.lo, r1.lo, r2.lo, r3.lo);
    let mb = huf.maxbits as usize;
    let tab = &huf.tab[..];
    let mask = (1usize << mb) - 1;
    let nf = if o4.len() < o1.len() { o4.len() } else { o1.len() };
    let mut i = 0usize;
    while i < nf && p0 >= l0 + mb && p1 >= l1 + mb && p2 >= l2 + mb && p3 >= l3 + mb {
        let q0 = p0 - mb;
        let q1 = p1 - mb;
        let q2 = p2 - mb;
        let q3 = p3 - mb;
        let e0 = tab[((load64(d, q0 >> 3) >> (q0 & 7)) as usize) & mask];
        let e1 = tab[((load64(d, q1 >> 3) >> (q1 & 7)) as usize) & mask];
        let e2 = tab[((load64(d, q2 >> 3) >> (q2 & 7)) as usize) & mask];
        let e3 = tab[((load64(d, q3 >> 3) >> (q3 & 7)) as usize) & mask];
        o1[i] = e0 as u8;
        o2[i] = e1 as u8;
        o3[i] = e2 as u8;
        o4[i] = e3 as u8;
        p0 -= (e0 >> 8) as usize;
        p1 -= (e1 >> 8) as usize;
        p2 -= (e2 >> 8) as usize;
        p3 -= (e3 >> 8) as usize;
        i += 1;
    }
    huf_finish(huf, d, l0, p0, o1, i)?;
    huf_finish(huf, d, l1, p1, o2, i)?;
    huf_finish(huf, d, l2, p2, o3, i)?;
    huf_finish(huf, d, l3, p3, o4, i)
}
