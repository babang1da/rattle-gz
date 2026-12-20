// CRC-32 (IEEE 802.3, the gzip polynomial 0xEDB88320), slice-by-16, and the combine of two CRCs.
// Not formally verified: tested against zlib and gzip in tests/run.sh.

pub struct Crc {
    t: Box<[[u32; 256]; 16]>,
}

impl Crc {
    pub fn new() -> Crc {
        let mut t: Box<[[u32; 256]; 16]> = Box::new([[0u32; 256]; 16]);
        let mut i = 0usize;
        while i < 256 {
            let mut c = i as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
                k += 1;
            }
            t[0][i] = c;
            i += 1;
        }
        let mut n = 0usize;
        while n < 256 {
            let mut c = t[0][n];
            let mut k = 1usize;
            while k < 16 {
                c = t[0][(c & 0xff) as usize] ^ (c >> 8);
                t[k][n] = c;
                k += 1;
            }
            n += 1;
        }
        Crc { t }
    }

    /// One step over 16 bytes.
    #[inline(always)]
    fn step(t: &[[u32; 256]; 16], c: u32, b: &[u8]) -> u32 {
        let w0 = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) ^ c;
        let w1 = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
        let w2 = u32::from_le_bytes([b[8], b[9], b[10], b[11]]);
        let w3 = u32::from_le_bytes([b[12], b[13], b[14], b[15]]);
        t[15][(w0 & 0xff) as usize]
            ^ t[14][((w0 >> 8) & 0xff) as usize]
            ^ t[13][((w0 >> 16) & 0xff) as usize]
            ^ t[12][(w0 >> 24) as usize]
            ^ t[11][(w1 & 0xff) as usize]
            ^ t[10][((w1 >> 8) & 0xff) as usize]
            ^ t[9][((w1 >> 16) & 0xff) as usize]
            ^ t[8][(w1 >> 24) as usize]
            ^ t[7][(w2 & 0xff) as usize]
            ^ t[6][((w2 >> 8) & 0xff) as usize]
            ^ t[5][((w2 >> 16) & 0xff) as usize]
            ^ t[4][(w2 >> 24) as usize]
            ^ t[3][(w3 & 0xff) as usize]
            ^ t[2][((w3 >> 8) & 0xff) as usize]
            ^ t[1][((w3 >> 16) & 0xff) as usize]
            ^ t[0][(w3 >> 24) as usize]
    }

    /// One lane: continues `crc` over `data`, one dependent chain.
    fn update_one(&self, crc: u32, data: &[u8]) -> u32 {
        let t = &*self.t;
        let mut c = !crc;
        let mut chunks = data.chunks_exact(16);
        for b in &mut chunks {
            c = Crc::step(t, c, b);
        }
        for &x in chunks.remainder() {
            c = t[0][((c ^ x as u32) & 0xff) as usize] ^ (c >> 8);
        }
        !c
    }

    /// Continues `crc` (the value of everything before) over `data`. A long input is cut into four lanes
    /// that run side by side, since one chain of table lookups waits on itself; the lanes' CRCs are combined.
    pub fn update(&self, crc: u32, data: &[u8]) -> u32 {
        const LANES_FROM: usize = 1 << 14;
        if data.len() < LANES_FROM {
            return self.update_one(crc, data);
        }
        let t = &*self.t;
        let lane = data.len() / 4 / 16 * 16;
        let (a, rest) = data.split_at(lane);
        let (b, rest) = rest.split_at(lane);
        let (c, rest) = rest.split_at(lane);
        let (d, tail) = rest.split_at(lane);
        let (mut ca, mut cb, mut cc, mut cd) = (!crc, !0u32, !0u32, !0u32);
        let mut o = 0usize;
        while o < lane {
            ca = Crc::step(t, ca, &a[o..o + 16]);
            cb = Crc::step(t, cb, &b[o..o + 16]);
            cc = Crc::step(t, cc, &c[o..o + 16]);
            cd = Crc::step(t, cd, &d[o..o + 16]);
            o += 16;
        }
        let n = lane as u64;
        let mut total = combine(!ca, !cb, n);
        total = combine(total, !cc, n);
        total = combine(total, !cd, n);
        self.update_one(total, tail)
    }
}

fn times(mat: &[u32; 32], vec: u32) -> u32 {
    let mut sum = 0u32;
    let mut v = vec;
    let mut i = 0;
    while v != 0 {
        if v & 1 == 1 {
            sum ^= mat[i];
        }
        v >>= 1;
        i += 1;
    }
    sum
}

fn square(sq: &mut [u32; 32], mat: &[u32; 32]) {
    let mut n = 0;
    while n < 32 {
        sq[n] = times(mat, mat[n]);
        n += 1;
    }
}

/// The CRC of A followed by B, from the CRCs of both and the length of B (zlib's crc32_combine).
pub fn combine(crc1: u32, crc2: u32, len2: u64) -> u32 {
    if len2 == 0 {
        return crc1;
    }
    let mut even = [0u32; 32];
    let mut odd = [0u32; 32];
    odd[0] = 0xEDB8_8320;
    let mut row = 1u32;
    let mut n = 1;
    while n < 32 {
        odd[n] = row;
        row <<= 1;
        n += 1;
    }
    square(&mut even, &odd);
    square(&mut odd, &even);
    let mut crc1 = crc1;
    let mut len2 = len2;
    loop {
        square(&mut even, &odd);
        if len2 & 1 == 1 {
            crc1 = times(&even, crc1);
        }
        len2 >>= 1;
        if len2 == 0 {
            break;
        }
        square(&mut odd, &even);
        if len2 & 1 == 1 {
            crc1 = times(&odd, crc1);
        }
        len2 >>= 1;
        if len2 == 0 {
            break;
        }
    }
    crc1 ^ crc2
}
