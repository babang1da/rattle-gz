// An LZMA2 encoder (presets 0 to 6) and the .xz writer. Greedy parsing with one step of lazy matching over a hash chain:
// it makes valid streams of any xz decoder but its output is somewhat larger than liblzma's (which searches optimal parses).
use super::check::{Check, Crc32Tab};
use super::lzma::*;

pub struct Preset { pub dict: usize, pub depth: usize, pub nice: usize, pub lazy: bool, pub hash_bits: u32 }

pub fn preset(level: u32) -> Preset {
    match level {
        0 => Preset { dict: 1 << 18, depth: 4, nice: 24, lazy: false, hash_bits: 16 },
        1 => Preset { dict: 1 << 20, depth: 6, nice: 32, lazy: false, hash_bits: 17 },
        2 => Preset { dict: 1 << 21, depth: 8, nice: 48, lazy: false, hash_bits: 18 },
        3 => Preset { dict: 1 << 22, depth: 12, nice: 64, lazy: true, hash_bits: 19 },
        4 => Preset { dict: 1 << 22, depth: 24, nice: 64, lazy: true, hash_bits: 19 },
        5 => Preset { dict: 1 << 23, depth: 32, nice: 96, lazy: true, hash_bits: 20 },
        _ => Preset { dict: 1 << 23, depth: 48, nice: 128, lazy: true, hash_bits: 20 },
    }
}

struct Rc { low: u64, range: u32, cache: u8, cache_size: u64, out: Vec<u8> }

impl Rc {
    fn new() -> Rc { Rc { low: 0, range: 0xffffffff, cache: 0, cache_size: 1, out: Vec::new() } }
    fn shift_low(&mut self) {
        if (self.low as u32) < 0xff000000 || (self.low >> 32) != 0 {
            let carry = (self.low >> 32) as u8;
            let mut tmp = self.cache;
            loop {
                self.out.push(tmp.wrapping_add(carry));
                tmp = 0xff;
                self.cache_size -= 1;
                if self.cache_size == 0 { break; }
            }
            self.cache = ((self.low >> 24) & 0xff) as u8;
        }
        self.cache_size += 1;
        self.low = (self.low & 0x00ffffff) << 8;
    }
    #[inline(always)]
    fn bit(&mut self, probs: &mut [u16], i: usize, b: u32) {
        let p = probs[i] as u32;
        let bound = (self.range >> 11) * p;
        if b == 0 {
            self.range = bound;
            probs[i] = (p + ((2048 - p) >> 5)) as u16;
        } else {
            self.low += bound as u64;
            self.range -= bound;
            probs[i] = (p - (p >> 5)) as u16;
        }
        while self.range < (1 << 24) { self.range <<= 8; self.shift_low(); }
    }
    fn tree(&mut self, probs: &mut [u16], base: usize, bits: u32, v: u32) {
        let mut m = 1usize;
        for i in (0..bits).rev() {
            let b = (v >> i) & 1;
            self.bit(probs, base + m, b);
            m = (m << 1) | b as usize;
        }
    }
    fn rtree(&mut self, probs: &mut [u16], base: usize, bits: u32, v: u32) {
        let mut m = 1usize;
        for i in 0..bits {
            let b = (v >> i) & 1;
            self.bit(probs, base + m, b);
            m = (m << 1) | b as usize;
        }
    }
    fn direct(&mut self, v: u32, bits: u32) {
        for i in (0..bits).rev() {
            self.range >>= 1;
            if (v >> i) & 1 != 0 { self.low += self.range as u64; }
            while self.range < (1 << 24) { self.range <<= 8; self.shift_low(); }
        }
    }
    fn flush(&mut self) { for _ in 0..5 { self.shift_low(); } }
    fn pending(&self) -> usize { self.out.len() + self.cache_size as usize + 5 }
}

struct Model { probs: Vec<u16>, state: usize, reps: [u32; 4], lc: u32, lp: u32, pb: u32 }

impl Model {
    fn new(lc: u32, lp: u32, pb: u32) -> Model {
        Model { probs: vec![1024u16; LIT + (0x300usize << (lc + lp))], state: 0, reps: [0; 4], lc, lp, pb }
    }
    fn reset(&mut self) { for p in self.probs.iter_mut() { *p = 1024; } self.state = 0; self.reps = [0; 4]; }
}

fn slot_of(dist: u32) -> u32 {
    if dist < 4 { return dist; }
    let n = 31 - dist.leading_zeros();
    2 * n + ((dist >> (n - 1)) & 1)
}

fn enc_len(rc: &mut Rc, probs: &mut [u16], base: usize, pos_state: usize, len: usize) {
    let l = (len - 2) as u32;
    if l < 8 { rc.bit(probs, base, 0); rc.tree(probs, base + 2 + (pos_state << 3), 3, l); }
    else if l < 16 { rc.bit(probs, base, 1); rc.bit(probs, base + 1, 0); rc.tree(probs, base + 2 + 128 + (pos_state << 3), 3, l - 8); }
    else { rc.bit(probs, base, 1); rc.bit(probs, base + 1, 1); rc.tree(probs, base + 2 + 256, 8, l - 16); }
}

fn enc_dist(rc: &mut Rc, probs: &mut [u16], len: usize, dist: u32) {
    let ls = if len - 2 < 3 { len - 2 } else { 3 };
    let slot = slot_of(dist);
    rc.tree(probs, POS_SLOT + (ls << 6), 6, slot);
    if slot >= 4 {
        let fb = (slot >> 1) - 1;
        let base = (2 | (slot & 1)) << fb;
        let red = dist - base;
        if slot < 14 { rc.rtree(probs, SPEC + base as usize - slot as usize - 1, fb, red); }
        else { rc.direct(red >> 4, fb - 4); rc.rtree(probs, ALIGN, 4, red & 15); }
    }
}

struct Mf { head: Vec<u32>, prev: Vec<u32>, mask: usize, hb: u32 }

impl Mf {
    fn new(dict: usize, hb: u32) -> Mf { Mf { head: vec![0u32; 1 << hb], prev: vec![0u32; dict], mask: dict - 1, hb } }
    #[inline(always)]
    fn hash(&self, d: &[u8], i: usize) -> usize {
        let v = u32::from_le_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]);
        (v.wrapping_mul(2654435761) >> (32 - self.hb)) as usize
    }
    fn insert(&mut self, d: &[u8], i: usize) {
        if i + 4 > d.len() { return; }
        let h = self.hash(d, i);
        self.prev[i & self.mask] = self.head[h];
        self.head[h] = (i + 1) as u32;
    }
    /// The best match at `i` as (length, distance - 1, saving in bits), searching `depth` candidates.
    /// Best means most bits saved over literals, which prices the distance: a longer match far away can lose.
    fn find(&self, d: &[u8], i: usize, depth: usize, nice: usize, dict: usize) -> (usize, u32, i32) {
        if i + 4 > d.len() { return (0, 0, 0); }
        let maxl = if d.len() - i < 273 { d.len() - i } else { 273 };
        let mut best = 0usize;
        let mut bd = 0u32;
        let mut bs = 0i32;
        let mut cand = self.head[self.hash(d, i)] as usize;
        let mut left = depth;
        while cand > 0 && left > 0 && best < maxl {
            let c = cand - 1;
            if c >= i || i - c > dict { break; }
            if best == 0 || d[c + best] == d[i + best] {
                let mut l = 0usize;
                while l + 8 <= maxl {
                    let a = u64::from_le_bytes([d[c + l], d[c + l + 1], d[c + l + 2], d[c + l + 3], d[c + l + 4], d[c + l + 5], d[c + l + 6], d[c + l + 7]]);
                    let b = u64::from_le_bytes([d[i + l], d[i + l + 1], d[i + l + 2], d[i + l + 3], d[i + l + 4], d[i + l + 5], d[i + l + 6], d[i + l + 7]]);
                    let x = a ^ b;
                    if x != 0 { l += (x.trailing_zeros() / 8) as usize; break; }
                    l += 8;
                }
                if l + 8 > maxl { while l < maxl && d[c + l] == d[i + l] { l += 1; } }
                if l > maxl { l = maxl; }
                let dd = (i - c - 1) as u32;
                let sc = saving(l, dd);
                if l >= 2 && sc > bs {
                    best = l; bd = dd; bs = sc;
                    if l >= nice { break; }
                }
            }
            let nxt = self.prev[c & self.mask] as usize;
            if nxt >= cand { break; }
            cand = nxt;
            left -= 1;
        }
        if bs <= 0 { return (0, 0, 0); }
        (best, bd, bs)
    }
}

/// Bits saved by a match of `len` bytes at distance - 1 `dist`, against coding the bytes as literals (about 7 bits each).
fn saving(len: usize, dist: u32) -> i32 {
    let lg = (32 - (dist + 1).leading_zeros()) as i32; // bits in the distance
    7 * len as i32 - (14 + 2 * lg)
}

fn match_len(d: &[u8], i: usize, dist: usize) -> usize {
    if dist + 1 > i { return 0; }
    let c = i - dist - 1;
    let maxl = if d.len() - i < 273 { d.len() - i } else { 273 };
    let mut l = 0usize;
    while l < maxl && d[c + l] == d[i + l] { l += 1; }
    l
}

/// Encodes `data` (one block) as an LZMA2 stream, ending with the 0x00 byte. The dictionary starts empty.
pub fn lzma2_encode(data: &[u8], level: u32) -> Vec<u8> {
    let pr = preset(level);
    let (lc, lp, pb) = (3u32, 0u32, 2u32);
    let props = ((pb * 5 + lp) * 9 + lc) as u8;
    let dict = pr.dict;
    let mut model = Model::new(lc, lp, pb);
    let mut mf = Mf::new(dict, pr.hash_bits);
    let mut out: Vec<u8> = Vec::new();
    let n = data.len();
    let mut pos = 0usize;
    let mut need_dict_reset = true;
    let mut need_props = true;
    let mut need_state_reset = true;
    let pb_mask = (1usize << pb) - 1;
    while pos < n {
        let chunk_start = pos;
        let mut rc = Rc::new();
        let mut have = chunk_start; // bytes of history for this chunk: everything before it
        let _ = &mut have;
        while pos < n && pos - chunk_start < (1 << 21) - 300 && rc.pending() < 65536 - 48 {
            let pos_state = pos & pb_mask;
            // candidates: the four rep distances, and the hash chain
            let mut rep_len = 0usize;
            let mut rep_idx = 0usize;
            for k in 0..4usize {
                let dd = model.reps[k] as usize;
                let l = match_len(data, pos, dd);
                if l > rep_len { rep_len = l; rep_idx = k; }
            }
            let (mut mlen, mut mdist, msave) = mf.find(data, pos, pr.depth, pr.nice, dict);
            let mut use_rep = false;
            let rep_save = 7 * rep_len as i32 - (if rep_idx == 0 { 8 } else { 12 });
            if rep_len >= 2 && (rep_save + 3 >= msave || rep_len >= pr.nice) { use_rep = true; }
            else if mlen < 2 { mlen = 0; mdist = 0; }
            let mut lit = !use_rep && mlen < 2;
            if !lit && !use_rep && pr.lazy && mlen < pr.nice && pos + 1 < n {
                // one step of lazy matching: a clearly better match at the next byte wins
                let (_l2, _d2, s2) = mf.find(data, pos + 1, pr.depth, pr.nice, dict);
                if s2 > msave + 7 { lit = true; }
            }
            if lit && !use_rep && mlen < 2 && rep_len < 2 {
                // a one byte repeat of the last distance is cheaper than a literal sometimes
                let r0 = model.reps[0] as usize;
                if pos > r0 && data[pos] == data[pos - r0 - 1] && model.state >= 7 {
                    rc.bit(&mut model.probs, IS_MATCH + (model.state << 4) + pos_state, 1);
                    rc.bit(&mut model.probs, IS_REP + model.state, 1);
                    rc.bit(&mut model.probs, IS_REP_G0 + model.state, 0);
                    rc.bit(&mut model.probs, IS_REP0_LONG + (model.state << 4) + pos_state, 0);
                    model.state = if model.state < 7 { 9 } else { 11 };
                    mf.insert(data, pos);
                    pos += 1;
                    continue;
                }
            }
            if lit {
                rc.bit(&mut model.probs, IS_MATCH + (model.state << 4) + pos_state, 0);
                let prev = if pos > 0 { data[pos - 1] } else { 0 };
                let ls = (((pos & ((1usize << lp) - 1)) << lc) + ((prev as usize) >> (8 - lc))) as usize;
                let base = LIT + 0x300 * ls;
                let byte = data[pos] as u32;
                if model.state >= 7 {
                    let r0 = model.reps[0] as usize;
                    let mut mb = data[pos - r0 - 1] as u32;
                    let mut sym = byte + 0x100;
                    let mut offs = 0x100u32;
                    loop {
                        mb <<= 1;
                        let mbit = mb & offs;
                        let idx = base + (offs + mbit + (sym >> 8)) as usize;
                        let b = (sym >> 7) & 1;
                        sym <<= 1;
                        rc.bit(&mut model.probs, idx, b);
                        offs &= !(mb ^ sym);
                        if sym >= 0x10000 { break; }
                    }
                } else {
                    let mut sym = byte + 0x100;
                    while sym < 0x10000 {
                        let b = (sym >> 7) & 1;
                        rc.bit(&mut model.probs, base + (sym >> 8) as usize, b);
                        sym <<= 1;
                    }
                }
                model.state = if model.state < 4 { 0 } else if model.state < 10 { model.state - 3 } else { model.state - 6 };
                mf.insert(data, pos);
                pos += 1;
                continue;
            }
            let len;
            rc.bit(&mut model.probs, IS_MATCH + (model.state << 4) + pos_state, 1);
            if use_rep {
                len = rep_len;
                rc.bit(&mut model.probs, IS_REP + model.state, 1);
                if rep_idx == 0 {
                    rc.bit(&mut model.probs, IS_REP_G0 + model.state, 0);
                    rc.bit(&mut model.probs, IS_REP0_LONG + (model.state << 4) + pos_state, 1);
                } else {
                    rc.bit(&mut model.probs, IS_REP_G0 + model.state, 1);
                    let dist = model.reps[rep_idx];
                    if rep_idx == 1 { rc.bit(&mut model.probs, IS_REP_G1 + model.state, 0); }
                    else {
                        rc.bit(&mut model.probs, IS_REP_G1 + model.state, 1);
                        rc.bit(&mut model.probs, IS_REP_G2 + model.state, (rep_idx - 2) as u32);
                        if rep_idx == 3 { model.reps[3] = model.reps[2]; }
                        model.reps[2] = model.reps[1];
                    }
                    model.reps[1] = model.reps[0];
                    model.reps[0] = dist;
                }
                enc_len(&mut rc, &mut model.probs, REP_LEN, pos_state, len);
                model.state = if model.state < 7 { 8 } else { 11 };
            } else {
                len = mlen;
                rc.bit(&mut model.probs, IS_REP + model.state, 0);
                enc_len(&mut rc, &mut model.probs, MATCH_LEN, pos_state, len);
                enc_dist(&mut rc, &mut model.probs, len, mdist);
                model.reps[3] = model.reps[2];
                model.reps[2] = model.reps[1];
                model.reps[1] = model.reps[0];
                model.reps[0] = mdist;
                model.state = if model.state < 7 { 7 } else { 10 };
            }
            for k in 0..len { mf.insert(data, pos + k); }
            pos += len;
        }
        rc.flush();
        let usz = pos - chunk_start;
        let csz = rc.out.len();
        if csz >= usz || csz > 65536 {
            // not worth it: store the bytes (chunks of at most 64 KiB), and start the next LZMA chunk from a fresh state
            let mut s = chunk_start;
            while s < pos {
                let k = if pos - s < 65536 { pos - s } else { 65536 };
                out.push(if need_dict_reset { 1 } else { 2 });
                need_dict_reset = false;
                out.push(((k - 1) >> 8) as u8);
                out.push((k - 1) as u8);
                out.extend_from_slice(&data[s..s + k]);
                s += k;
            }
            need_props = true;
            need_state_reset = true;
            model.reset();
            continue;
        }
        let ctrl: u8 = if need_dict_reset { 0xe0 } else if need_props { 0xc0 } else if need_state_reset { 0xa0 } else { 0x80 };
        out.push(ctrl | (((usz - 1) >> 16) as u8));
        out.push(((usz - 1) >> 8) as u8);
        out.push((usz - 1) as u8);
        out.push(((csz - 1) >> 8) as u8);
        out.push((csz - 1) as u8);
        if ctrl >= 0xc0 { out.push(props); }
        out.extend_from_slice(&rc.out);
        need_dict_reset = false; need_props = false; need_state_reset = false;
    }
    out.push(0);
    out
}

fn put_varint(o: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 { o.push((v as u8) | 0x80); v >>= 7; }
    o.push(v as u8);
}

pub fn dict_prop(dict: usize) -> u8 {
    for b in 0..40u8 { if super::lzma::lzma2_dict_size(b).unwrap_or(0) >= dict as u64 { return b; } }
    40
}

/// One .xz stream with the blocks already encoded: `blocks` holds (lzma2 data, uncompressed size, check bytes).
pub fn write_xz(blocks: &[(Vec<u8>, u64, Vec<u8>)], check_id: u8, dict: usize) -> Vec<u8> {
    let crc = Crc32Tab::new();
    let mut o: Vec<u8> = vec![0xfd, b'7', b'z', b'X', b'Z', 0x00, 0x00, check_id];
    let c = crc.update(0, &[0x00, check_id]);
    o.extend_from_slice(&c.to_le_bytes());
    let mut recs: Vec<(u64, u64)> = Vec::new();
    for (data, usz, chk) in blocks {
        let mut h = vec![2u8, 0x00, 0x21, 0x01, dict_prop(dict), 0, 0, 0];
        let hc = crc.update(0, &h);
        h.extend_from_slice(&hc.to_le_bytes());
        o.extend_from_slice(&h);
        o.extend_from_slice(data);
        let used = h.len() + data.len();
        let pad = (4 - used % 4) % 4;
        for _ in 0..pad { o.push(0); }
        o.extend_from_slice(chk);
        recs.push(((h.len() + data.len() + chk.len()) as u64, *usz));
    }
    let mut idx: Vec<u8> = vec![0x00];
    put_varint(&mut idx, recs.len() as u64);
    for (u, un) in recs.iter() { put_varint(&mut idx, *u); put_varint(&mut idx, *un); }
    while idx.len() % 4 != 0 { idx.push(0); }
    let ic = crc.update(0, &idx);
    idx.extend_from_slice(&ic.to_le_bytes());
    o.extend_from_slice(&idx);
    let back = (idx.len() / 4 - 1) as u32;
    let mut f = back.to_le_bytes().to_vec();
    f.push(0x00); f.push(check_id);
    let fc = crc.update(0, &f);
    o.extend_from_slice(&fc.to_le_bytes());
    o.extend_from_slice(&f);
    o.extend_from_slice(b"YZ");
    o
}

pub fn check_of(id: u8, data: &[u8]) -> Vec<u8> {
    let mut c = Check::new(id);
    c.update(data);
    c.finish()
}

/// Compresses `data` into a complete .xz file. `block` is the uncompressed size of each block (0 = one block);
/// blocks are encoded on `threads` threads.
pub fn compress_xz(data: &[u8], level: u32, check_id: u8, block: usize, threads: usize) -> Vec<u8> {
    let pr = preset(level);
    let bs = if block == 0 || block >= data.len() { data.len().max(1) } else { block };
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    let mut s = 0usize;
    while s < data.len() { let e = if data.len() - s < bs { data.len() } else { s + bs }; ranges.push((s, e)); s = e; }
    let enc = |r: &(usize, usize)| -> (Vec<u8>, u64, Vec<u8>) {
        let d = &data[r.0..r.1];
        (lzma2_encode(d, level), d.len() as u64, check_of(check_id, d))
    };
    let blocks: Vec<(Vec<u8>, u64, Vec<u8>)> = if threads <= 1 || ranges.len() <= 1 {
        ranges.iter().map(|r| enc(r)).collect()
    } else {
        let next = std::sync::atomic::AtomicUsize::new(0);
        let mut parts: Vec<(usize, (Vec<u8>, u64, Vec<u8>))> = std::thread::scope(|sc| {
            let mut hs = Vec::new();
            for _ in 0..threads {
                let (next, ranges, enc) = (&next, &ranges, &enc);
                hs.push(sc.spawn(move || {
                    let mut mine = Vec::new();
                    loop {
                        let k = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        if k >= ranges.len() { break; }
                        mine.push((k, enc(&ranges[k])));
                    }
                    mine
                }));
            }
            let mut all = Vec::new();
            for h in hs { for x in h.join().unwrap() { all.push(x); } }
            all
        });
        parts.sort_by_key(|x| x.0);
        parts.into_iter().map(|x| x.1).collect()
    };
    let blocks = if blocks.is_empty() { vec![(vec![0u8], 0u64, check_of(check_id, &[]))] } else { blocks };
    // an empty input is an .xz file with no blocks
    if data.is_empty() { return write_xz(&[], check_id, pr.dict); }
    write_xz(&blocks, check_id, pr.dict)
}
