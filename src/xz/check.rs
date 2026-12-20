// Integrity checks of the .xz format: CRC-32, CRC-64 (ECMA-182, reflected) and SHA-256.

pub struct Crc32Tab { t: Vec<u32> } // 8 tables of 256, slicing-by-8

impl Crc32Tab {
    pub fn new() -> Crc32Tab {
        let mut t = vec![0u32; 8 * 256];
        for n in 0..256usize {
            let mut c = n as u32;
            for _ in 0..8 { c = if c & 1 != 0 { 0xedb88320 ^ (c >> 1) } else { c >> 1 }; }
            t[n] = c;
        }
        for n in 0..256usize {
            let mut c = t[n];
            for k in 1..8usize {
                c = t[(c & 0xff) as usize] ^ (c >> 8);
                t[k * 256 + n] = c;
            }
        }
        Crc32Tab { t }
    }
    /// Continues a CRC-32: `crc` is the value returned by an earlier call (0 to start).
    pub fn update(&self, crc: u32, data: &[u8]) -> u32 {
        let t = &self.t;
        let mut c = !crc;
        let mut i = 0usize;
        let n = data.len();
        while i + 8 <= n {
            let a = u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]) ^ c;
            let b = u32::from_le_bytes([data[i + 4], data[i + 5], data[i + 6], data[i + 7]]);
            c = t[7 * 256 + (a & 0xff) as usize] ^ t[6 * 256 + ((a >> 8) & 0xff) as usize]
                ^ t[5 * 256 + ((a >> 16) & 0xff) as usize] ^ t[4 * 256 + (a >> 24) as usize]
                ^ t[3 * 256 + (b & 0xff) as usize] ^ t[2 * 256 + ((b >> 8) & 0xff) as usize]
                ^ t[256 + ((b >> 16) & 0xff) as usize] ^ t[(b >> 24) as usize];
            i += 8;
        }
        while i < n {
            c = t[((c ^ data[i] as u32) & 0xff) as usize] ^ (c >> 8);
            i += 1;
        }
        !c
    }
}

pub struct Crc64Tab { t: Vec<u64> }

impl Crc64Tab {
    pub fn new() -> Crc64Tab {
        let mut t = vec![0u64; 8 * 256];
        for n in 0..256usize {
            let mut c = n as u64;
            for _ in 0..8 { c = if c & 1 != 0 { 0xc96c5795d7870f42u64 ^ (c >> 1) } else { c >> 1 }; }
            t[n] = c;
        }
        for n in 0..256usize {
            let mut c = t[n];
            for k in 1..8usize {
                c = t[(c & 0xff) as usize] ^ (c >> 8);
                t[k * 256 + n] = c;
            }
        }
        Crc64Tab { t }
    }
    pub fn update(&self, crc: u64, data: &[u8]) -> u64 {
        let t = &self.t;
        let mut c = !crc;
        let mut i = 0usize;
        let n = data.len();
        while i + 8 <= n {
            let a = u64::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3], data[i + 4], data[i + 5], data[i + 6], data[i + 7]]) ^ c;
            c = t[7 * 256 + (a & 0xff) as usize] ^ t[6 * 256 + ((a >> 8) & 0xff) as usize]
                ^ t[5 * 256 + ((a >> 16) & 0xff) as usize] ^ t[4 * 256 + ((a >> 24) & 0xff) as usize]
                ^ t[3 * 256 + ((a >> 32) & 0xff) as usize] ^ t[2 * 256 + ((a >> 40) & 0xff) as usize]
                ^ t[256 + ((a >> 48) & 0xff) as usize] ^ t[(a >> 56) as usize];
            i += 8;
        }
        while i < n {
            c = t[((c ^ data[i] as u64) & 0xff) as usize] ^ (c >> 8);
            i += 1;
        }
        !c
    }
}

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub struct Sha256 { h: [u32; 8], buf: [u8; 64], nbuf: usize, len: u64 }

impl Sha256 {
    pub fn new() -> Sha256 {
        Sha256 { h: [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19], buf: [0u8; 64], nbuf: 0, len: 0 }
    }
    fn block(h: &mut [u32; 8], b: &[u8]) {
        let mut w = [0u32; 64];
        for i in 0..16usize { w[i] = u32::from_be_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]]); }
        for i in 16..64usize {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let (mut a, mut bb, mut c, mut d, mut e, mut f, mut g, mut hh) = (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64usize {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & bb) ^ (a & c) ^ (bb & c);
            let t2 = s0.wrapping_add(maj);
            hh = g; g = f; f = e; e = d.wrapping_add(t1); d = c; c = bb; bb = a; a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a); h[1] = h[1].wrapping_add(bb); h[2] = h[2].wrapping_add(c); h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e); h[5] = h[5].wrapping_add(f); h[6] = h[6].wrapping_add(g); h[7] = h[7].wrapping_add(hh);
    }
    pub fn update(&mut self, data: &[u8]) {
        self.len = self.len.wrapping_add(data.len() as u64);
        let mut i = 0usize;
        if self.nbuf > 0 {
            while i < data.len() && self.nbuf < 64 { self.buf[self.nbuf] = data[i]; self.nbuf += 1; i += 1; }
            if self.nbuf == 64 { let b = self.buf; Sha256::block(&mut self.h, &b); self.nbuf = 0; }
        }
        while i + 64 <= data.len() { Sha256::block(&mut self.h, &data[i..i + 64]); i += 64; }
        while i < data.len() { self.buf[self.nbuf] = data[i]; self.nbuf += 1; i += 1; }
    }
    pub fn finish(&mut self) -> Vec<u8> {
        let bits = self.len.wrapping_mul(8);
        let mut pad = vec![0x80u8];
        let rem = (self.nbuf + 1) % 64;
        let zeros = if rem <= 56 { 56 - rem } else { 120 - rem };
        for _ in 0..zeros { pad.push(0); }
        pad.extend_from_slice(&bits.to_be_bytes());
        let keep = self.len;
        self.update(&pad);
        self.len = keep;
        let mut out = Vec::with_capacity(32);
        for i in 0..8usize { out.extend_from_slice(&self.h[i].to_be_bytes()); }
        out
    }
}

/// Size in bytes of the check field for a check id (0 to 15), as the .xz spec lays out.
pub fn check_size(id: u8) -> usize {
    match id { 0 => 0, 1..=3 => 4, 4..=6 => 8, 7..=9 => 16, 10..=12 => 32, _ => 64 }
}

pub fn check_name(id: u8) -> &'static str {
    match id { 0 => "None", 1 => "CRC32", 4 => "CRC64", 10 => "SHA-256", 2 | 3 => "Unknown-2/3", _ => "Unknown" }
}

/// True for the check ids that this decoder can verify.
pub fn check_supported(id: u8) -> bool { id == 0 || id == 1 || id == 4 || id == 10 }

/// A running check over the uncompressed data of one block.
pub struct Check { id: u8, c32: u32, c64: u64, sha: Option<Sha256>, t32: Option<Crc32Tab>, t64: Option<Crc64Tab> }

impl Check {
    pub fn new(id: u8) -> Check {
        Check {
            id, c32: 0, c64: 0,
            sha: if id == 10 { Some(Sha256::new()) } else { None },
            t32: if id == 1 { Some(Crc32Tab::new()) } else { None },
            t64: if id == 4 { Some(Crc64Tab::new()) } else { None },
        }
    }
    pub fn update(&mut self, d: &[u8]) {
        match self.id {
            1 => { if let Some(t) = &self.t32 { self.c32 = t.update(self.c32, d); } }
            4 => { if let Some(t) = &self.t64 { self.c64 = t.update(self.c64, d); } }
            10 => { if let Some(s) = &mut self.sha { s.update(d); } }
            _ => {}
        }
    }
    /// The expected check field bytes (little endian CRCs, raw SHA-256 digest).
    pub fn finish(&mut self) -> Vec<u8> {
        match self.id {
            1 => self.c32.to_le_bytes().to_vec(),
            4 => self.c64.to_le_bytes().to_vec(),
            10 => match &mut self.sha { Some(s) => s.finish(), None => Vec::new() },
            _ => Vec::new(),
        }
    }
}
