// XXH64 (seed 0), the content checksum of Zstandard frames. Written from the public algorithm description.
const P1: u64 = 11400714785074694791;
const P2: u64 = 14029467366897019727;
const P3: u64 = 1609587929392839161;
const P4: u64 = 9650029242287828579;
const P5: u64 = 2870177450012600261;

#[inline(always)]
fn rd64(d: &[u8], i: usize) -> u64 {
    let s = &d[i..i + 8];
    u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]])
}
#[inline(always)]
fn rd32(d: &[u8], i: usize) -> u64 {
    let s = &d[i..i + 4];
    u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as u64
}
#[inline(always)]
fn round(acc: u64, input: u64) -> u64 {
    acc.wrapping_add(input.wrapping_mul(P2)).rotate_left(31).wrapping_mul(P1)
}
#[inline(always)]
fn merge(acc: u64, val: u64) -> u64 {
    (acc ^ round(0, val)).wrapping_mul(P1).wrapping_add(P4)
}

pub struct Xxh64 {
    v1: u64,
    v2: u64,
    v3: u64,
    v4: u64,
    buf: [u8; 32],
    nbuf: usize,
    total: u64,
}

impl Xxh64 {
    pub fn new() -> Xxh64 {
        Xxh64 { v1: P1.wrapping_add(P2), v2: P2, v3: 0, v4: 0u64.wrapping_sub(P1), buf: [0u8; 32], nbuf: 0, total: 0 }
    }
    #[inline(always)]
    fn stripe(&mut self, d: &[u8], i: usize) {
        self.v1 = round(self.v1, rd64(d, i));
        self.v2 = round(self.v2, rd64(d, i + 8));
        self.v3 = round(self.v3, rd64(d, i + 16));
        self.v4 = round(self.v4, rd64(d, i + 24));
    }
    pub fn update(&mut self, data: &[u8]) {
        self.total = self.total.wrapping_add(data.len() as u64);
        let mut i = 0usize;
        if self.nbuf > 0 {
            let take = if data.len() < 32 - self.nbuf { data.len() } else { 32 - self.nbuf };
            self.buf[self.nbuf..self.nbuf + take].copy_from_slice(&data[..take]);
            self.nbuf += take;
            i = take;
            if self.nbuf < 32 { return; }
            let b = self.buf;
            self.stripe(&b, 0);
            self.nbuf = 0;
        }
        while i + 32 <= data.len() {
            self.stripe(data, i);
            i += 32;
        }
        let rest = data.len() - i;
        if rest > 0 {
            self.buf[..rest].copy_from_slice(&data[i..]);
            self.nbuf = rest;
        }
    }
    pub fn digest(&self) -> u64 {
        let mut h: u64;
        if self.total >= 32 {
            h = self.v1.rotate_left(1).wrapping_add(self.v2.rotate_left(7)).wrapping_add(self.v3.rotate_left(12)).wrapping_add(self.v4.rotate_left(18));
            h = merge(h, self.v1);
            h = merge(h, self.v2);
            h = merge(h, self.v3);
            h = merge(h, self.v4);
        } else {
            h = self.v3.wrapping_add(P5);
        }
        h = h.wrapping_add(self.total);
        let n = self.nbuf;
        let mut i = 0usize;
        while i + 8 <= n {
            h ^= round(0, rd64(&self.buf, i));
            h = h.rotate_left(27).wrapping_mul(P1).wrapping_add(P4);
            i += 8;
        }
        if i + 4 <= n {
            h ^= rd32(&self.buf, i).wrapping_mul(P1);
            h = h.rotate_left(23).wrapping_mul(P2).wrapping_add(P3);
            i += 4;
        }
        while i < n {
            h ^= (self.buf[i] as u64).wrapping_mul(P5);
            h = h.rotate_left(11).wrapping_mul(P1);
            i += 1;
        }
        h ^= h >> 33;
        h = h.wrapping_mul(P2);
        h ^= h >> 29;
        h = h.wrapping_mul(P3);
        h ^= h >> 32;
        h
    }
}
