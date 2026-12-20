// The filters that can precede LZMA2 in a block: delta and the branch converters (BCJ), decoding direction.
use super::{Sink, XzError};

pub const ID_DELTA: u64 = 0x03;
pub const ID_X86: u64 = 0x04;
pub const ID_PPC: u64 = 0x05;
pub const ID_IA64: u64 = 0x06;
pub const ID_ARM: u64 = 0x07;
pub const ID_ARMT: u64 = 0x08;
pub const ID_SPARC: u64 = 0x09;
pub const ID_ARM64: u64 = 0x0a;
pub const ID_RISCV: u64 = 0x0b;
pub const ID_LZMA2: u64 = 0x21;

pub fn is_filter_id(id: u64) -> bool {
    id == ID_DELTA || (id >= ID_X86 && id <= ID_ARM64)
}

pub struct FilterSpec { pub id: u64, pub props: Vec<u8> }

/// Validates the properties of a filter and returns its start offset (BCJ) or distance (delta).
pub fn check_props(f: &FilterSpec) -> Result<u32, XzError> {
    if f.id == ID_DELTA {
        if f.props.len() != 1 { return Err(XzError::Unsupported("delta properties")); }
        return Ok(f.props[0] as u32 + 1);
    }
    if f.props.is_empty() { return Ok(0); }
    if f.props.len() != 4 { return Err(XzError::Unsupported("BCJ properties")); }
    let off = u32::from_le_bytes([f.props[0], f.props[1], f.props[2], f.props[3]]);
    let align = match f.id { ID_X86 => 1, ID_ARMT | ID_RISCV => 2, ID_IA64 => 16, _ => 4 };
    if off % align != 0 { return Err(XzError::Unsupported("BCJ start offset")); }
    Ok(off)
}

pub struct FilterSink<'a> {
    id: u64,
    dist: usize,
    hist: [u8; 256],
    hpos: usize,
    now: u32,
    prev_mask: u32,
    prev_pos: u32,
    pending: Vec<u8>,
    inner: &'a mut dyn Sink,
}

impl<'a> FilterSink<'a> {
    pub fn new(f: &FilterSpec, inner: &'a mut dyn Sink) -> Result<FilterSink<'a>, XzError> {
        let v = check_props(f)?;
        Ok(FilterSink {
            id: f.id,
            dist: if f.id == ID_DELTA { v as usize } else { 0 },
            hist: [0u8; 256],
            hpos: 0,
            now: if f.id == ID_DELTA { 0 } else { v },
            prev_mask: 0,
            prev_pos: 0xfffffffb,
            pending: Vec::new(),
            inner,
        })
    }
}

fn ms_byte(b: u8) -> bool { b == 0 || b == 0xff }

/// x86 BCJ decoder step over `buf`; returns how many bytes are final.
fn x86(prev_mask: &mut u32, prev_pos: &mut u32, now: u32, buf: &mut [u8]) -> usize {
    const ALLOWED: [bool; 8] = [true, true, true, false, true, false, false, false];
    const BITNO: [u32; 8] = [0, 1, 2, 2, 3, 3, 3, 3];
    let size = buf.len();
    if size < 5 { return 0; }
    let mut pm = *prev_mask;
    let mut pp = *prev_pos;
    if now.wrapping_sub(pp) > 5 { pp = now.wrapping_sub(5); }
    let limit = size - 5;
    let mut i = 0usize;
    while i <= limit {
        let b = buf[i];
        if b != 0xe8 && b != 0xe9 { i += 1; continue; }
        let offset = now.wrapping_add(i as u32).wrapping_sub(pp);
        pp = now.wrapping_add(i as u32);
        if offset > 5 {
            pm = 0;
        } else {
            for _ in 0..offset { pm &= 0x77; pm <<= 1; }
        }
        let b4 = buf[i + 4];
        if ms_byte(b4) && ALLOWED[((pm >> 1) & 7) as usize] && (pm >> 1) < 0x10 {
            let mut src = ((b4 as u32) << 24) | ((buf[i + 3] as u32) << 16) | ((buf[i + 2] as u32) << 8) | buf[i + 1] as u32;
            let mut dest: u32;
            loop {
                dest = src.wrapping_sub(now.wrapping_add(i as u32).wrapping_add(5));
                if pm == 0 { break; }
                let k = BITNO[(pm >> 1) as usize];
                let bb = (dest >> (24 - k * 8)) as u8;
                if !ms_byte(bb) { break; }
                src = dest ^ ((1u32 << (32 - k * 8)) - 1);
            }
            buf[i + 4] = !(((dest >> 24) & 1).wrapping_sub(1)) as u8;
            buf[i + 3] = (dest >> 16) as u8;
            buf[i + 2] = (dest >> 8) as u8;
            buf[i + 1] = dest as u8;
            i += 5;
            pm = 0;
        } else {
            i += 1;
            pm |= 1;
            if ms_byte(b4) { pm |= 0x10; }
        }
    }
    *prev_mask = pm;
    *prev_pos = pp;
    i
}

fn arm(now: u32, buf: &mut [u8]) -> usize {
    let size = buf.len() & !3usize;
    let mut i = 0usize;
    while i < size {
        if buf[i + 3] == 0xeb {
            let src = ((buf[i + 2] as u32) << 16) | ((buf[i + 1] as u32) << 8) | buf[i] as u32;
            let dest = (src << 2).wrapping_sub(now.wrapping_add(i as u32).wrapping_add(8)) >> 2;
            buf[i + 2] = (dest >> 16) as u8;
            buf[i + 1] = (dest >> 8) as u8;
            buf[i] = dest as u8;
        }
        i += 4;
    }
    i
}

fn armt(now: u32, buf: &mut [u8]) -> usize {
    let size = buf.len();
    if size < 4 { return 0; }
    let mut i = 0usize;
    while i + 4 <= size {
        if (buf[i + 1] & 0xf8) == 0xf0 && (buf[i + 3] & 0xf8) == 0xf8 {
            let src = (((buf[i + 1] & 7) as u32) << 19) | ((buf[i] as u32) << 11) | (((buf[i + 3] & 7) as u32) << 8) | buf[i + 2] as u32;
            let dest = (src << 1).wrapping_sub(now.wrapping_add(i as u32).wrapping_add(4)) >> 1;
            buf[i + 1] = 0xf0 | ((dest >> 19) & 7) as u8;
            buf[i] = (dest >> 11) as u8;
            buf[i + 3] = 0xf8 | ((dest >> 8) & 7) as u8;
            buf[i + 2] = dest as u8;
            i += 2;
        }
        i += 2;
    }
    i
}

fn ppc(now: u32, buf: &mut [u8]) -> usize {
    let size = buf.len() & !3usize;
    let mut i = 0usize;
    while i < size {
        if (buf[i] >> 2) == 0x12 && (buf[i + 3] & 3) == 1 {
            let src = (((buf[i] & 3) as u32) << 24) | ((buf[i + 1] as u32) << 16) | ((buf[i + 2] as u32) << 8) | (buf[i + 3] & !3u8) as u32;
            let dest = src.wrapping_sub(now.wrapping_add(i as u32));
            buf[i] = 0x48 | ((dest >> 24) & 3) as u8;
            buf[i + 1] = (dest >> 16) as u8;
            buf[i + 2] = (dest >> 8) as u8;
            buf[i + 3] = (buf[i + 3] & 3) | (dest as u8);
        }
        i += 4;
    }
    i
}

fn sparc(now: u32, buf: &mut [u8]) -> usize {
    let size = buf.len() & !3usize;
    let mut i = 0usize;
    while i < size {
        if (buf[i] == 0x40 && (buf[i + 1] & 0xc0) == 0x00) || (buf[i] == 0x7f && (buf[i + 1] & 0xc0) == 0xc0) {
            let src = u32::from_be_bytes([buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]);
            let dest = (src << 2).wrapping_sub(now.wrapping_add(i as u32)) >> 2;
            let dest = ((0u32.wrapping_sub((dest >> 22) & 1) << 22) & 0x3fffffff) | (dest & 0x3fffff) | 0x40000000;
            let b = dest.to_be_bytes();
            buf[i] = b[0]; buf[i + 1] = b[1]; buf[i + 2] = b[2]; buf[i + 3] = b[3];
        }
        i += 4;
    }
    i
}

fn ia64(now: u32, buf: &mut [u8]) -> usize {
    const BRANCH: [u32; 32] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 4, 6, 6, 0, 0, 7, 7, 4, 4, 0, 0, 4, 4, 0, 0];
    let size = buf.len();
    let mut i = 0usize;
    while i + 16 <= size {
        let mask = BRANCH[(buf[i] & 0x1f) as usize];
        let mut bit_pos = 5usize;
        for slot in 0..3usize {
            if (mask >> slot) & 1 != 0 {
                let byte_pos = bit_pos >> 3;
                let bit_res = (bit_pos & 7) as u32;
                let mut instr = 0u64;
                for j in 0..6usize { instr += (buf[i + j + byte_pos] as u64) << (8 * j); }
                let mut norm = instr >> bit_res;
                if ((norm >> 37) & 0xf) == 0x5 && ((norm >> 9) & 0x7) == 0 {
                    let mut src = ((norm >> 13) & 0xfffff) as u32;
                    src |= (((norm >> 36) & 1) as u32) << 20;
                    src <<= 4;
                    let dest = src.wrapping_sub(now.wrapping_add(i as u32)) >> 4;
                    norm &= !(0x8fffffu64 << 13);
                    norm |= ((dest & 0xfffff) as u64) << 13;
                    norm |= ((dest & 0x100000) as u64) << (36 - 20);
                    instr &= (1u64 << bit_res) - 1;
                    instr |= norm << bit_res;
                    for j in 0..6usize { buf[i + j + byte_pos] = (instr >> (8 * j)) as u8; }
                }
            }
            bit_pos += 41;
        }
        i += 16;
    }
    i
}

fn arm64(now: u32, buf: &mut [u8]) -> usize {
    let size = buf.len() & !3usize;
    let mut i = 0usize;
    while i < size {
        let pc = now.wrapping_add(i as u32);
        let mut instr = u32::from_le_bytes([buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]);
        if (instr >> 26) == 0x25 {
            let dest = instr.wrapping_sub(pc >> 2);
            instr = 0x94000000 | (dest & 0x03ffffff);
            let b = instr.to_le_bytes();
            buf[i] = b[0]; buf[i + 1] = b[1]; buf[i + 2] = b[2]; buf[i + 3] = b[3];
        } else if (instr & 0x9f000000) == 0x90000000 {
            let src = ((instr >> 29) & 3) | ((instr >> 3) & 0x001ffffc);
            if (src.wrapping_add(0x00020000) & 0x001c0000) == 0 {
                let dest = src.wrapping_sub(pc >> 12);
                instr &= 0x9000001f;
                instr |= (dest & 3) << 29;
                instr |= (dest & 0x0003fffc) << 3;
                instr |= 0u32.wrapping_sub(dest & 0x00020000) & 0x00e00000;
                let b = instr.to_le_bytes();
                buf[i] = b[0]; buf[i + 1] = b[1]; buf[i + 2] = b[2]; buf[i + 3] = b[3];
            }
        }
        i += 4;
    }
    i
}

impl<'a> Sink for FilterSink<'a> {
    fn write(&mut self, data: &[u8]) -> Result<(), XzError> {
        if self.id == ID_DELTA {
            let mut tmp = data.to_vec();
            let d = self.dist;
            let mut p = self.hpos;
            for x in tmp.iter_mut() {
                let v = x.wrapping_add(self.hist[(p + 256 - d) & 255]);
                self.hist[p & 255] = v;
                *x = v;
                p += 1;
            }
            self.hpos = p & 255;
            return self.inner.write(&tmp);
        }
        self.pending.extend_from_slice(data);
        let now = self.now;
        let n = match self.id {
            ID_X86 => x86(&mut self.prev_mask, &mut self.prev_pos, now, &mut self.pending[..]),
            ID_ARM => arm(now, &mut self.pending[..]),
            ID_ARMT => armt(now, &mut self.pending[..]),
            ID_PPC => ppc(now, &mut self.pending[..]),
            ID_SPARC => sparc(now, &mut self.pending[..]),
            ID_ARM64 => arm64(now, &mut self.pending[..]),
            ID_IA64 => ia64(now, &mut self.pending[..]),
            _ => return Err(XzError::Unsupported("filter")),
        };
        if n > 0 {
            self.inner.write(&self.pending[..n])?;
            self.pending.drain(..n);
            self.now = self.now.wrapping_add(n as u32);
        }
        Ok(())
    }
    fn finish(&mut self) -> Result<(), XzError> {
        if !self.pending.is_empty() {
            self.inner.write(&self.pending[..])?;
            self.pending.clear();
        }
        self.inner.finish()
    }
}
