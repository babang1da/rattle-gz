// Whole-buffer compression and decompression in the three formats. The deflate coding itself is the
// verified code of the zlib example (through the `gzcore` and `codec` crates); everything here is the
// framing around it (gzip header and trailer, CRC-32, splitting into blocks, threads).

use crate::crc32::{self, Crc};
use crate::gzip::{self, HeaderError};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::vec::Zeroable;

/// No deflate stream is more than this many times as long as its output allows (RFC 1951: 1032:1).
const MOST_RATIO: usize = 1032;
const FIRST_ROOM: usize = 1 << 16;
const PARALLEL_CRC_FROM: usize = 1 << 22;

#[derive(Clone, Copy, PartialEq)]
pub enum Format {
    Gzip,
    Zlib,
    Raw,
    Zstd,
}

pub enum DecErr {
    NotGzip,
    Method,
    Flags(u8),
    Truncated,
    HeaderCrc,
    Crc,
    Length,
    Corrupt,
    TooBig,
    Zstd(String),
}

pub struct Decoded {
    pub data: Vec<u8>, // the first `len` bytes are the output
    pub len: usize,
    pub garbage: u8, // 0 none, 1 trailing garbage, 2 trailing zeros
    pub mtime: u32,
    pub name: Option<Vec<u8>>,
}

pub fn crc_of(crc: &Crc, data: &[u8], threads: usize) -> u32 {
    if threads < 2 || data.len() < PARALLEL_CRC_FROM {
        return crc.update(0, data);
    }
    let chunk = (data.len() + threads - 1) / threads;
    let parts: Vec<(u32, usize)> = std::thread::scope(|s| {
        let mut handles = Vec::new();
        for c in data.chunks(chunk) {
            handles.push(s.spawn(move || (crc.update(0, c), c.len())));
        }
        let mut res = Vec::new();
        for h in handles {
            res.push(h.join().unwrap());
        }
        res
    });
    let mut total = 0u32;
    let mut first = true;
    for (c, n) in parts {
        total = if first { c } else { crc32::combine(total, c, n as u64) };
        first = false;
    }
    total
}

/// Runs `decode` on a zeroed buffer at `data[used..]`, with more room each time it says `TooSmall`,
/// until it fits. `cap` is the most that the stream can possibly need.
fn decode_growing<F>(
    data: &mut Vec<u8>,
    used: usize,
    first_room: usize,
    cap: usize,
    mut decode: F,
) -> Result<(usize, usize), DecErr>
where
    F: FnMut(&mut [u8]) -> Result<(usize, usize), codec::Error>,
{
    let mut room = first_room.max(1).min(cap);
    loop {
        if data.len() < used + room {
            let more = used + room - data.len();
            data.extend_zeroed(more);
        }
        match decode(&mut data[used..used + room]) {
            Ok(r) => return Ok(r),
            Err(codec::Error::TooSmall) => {
                if room >= cap {
                    return Err(DecErr::Corrupt);
                }
                room = room.saturating_mul(2).min(cap);
            }
            Err(_) => return Err(DecErr::Corrupt),
        }
    }
}

fn clamp(v: u64) -> usize {
    if v > usize::MAX as u64 { usize::MAX } else { v as usize }
}

pub fn gunzip(input: &[u8], crc: &Crc, threads: usize, max_out: u64) -> Result<Decoded, DecErr> {
    let hint = if input.len() >= 18 {
        let n = input.len();
        u32::from_le_bytes([input[n - 4], input[n - 3], input[n - 2], input[n - 1]]) as usize
    } else {
        0
    };
    let mut data: Vec<u8> = Vec::new();
    let mut used = 0usize;
    let mut pos = 0usize;
    let mut members = 0usize;
    let mut last = hint;
    let mut mtime = 0u32;
    let mut name: Option<Vec<u8>> = None;
    let mut garbage = 0u8;
    loop {
        let h = match gzip::parse_header(&input[pos..], crc) {
            Ok(h) => h,
            Err(e) => {
                return Err(match e {
                    HeaderError::NotGzip => DecErr::NotGzip,
                    HeaderError::Method => DecErr::Method,
                    HeaderError::Flags(f) => DecErr::Flags(f),
                    HeaderError::Truncated => DecErr::Truncated,
                    HeaderError::BadHeaderCrc => DecErr::HeaderCrc,
                });
            }
        };
        if members == 0 {
            mtime = h.mtime;
            name = h.name.clone();
        }
        let body = &input[pos + h.len..];
        let by_ratio = body.len().saturating_mul(MOST_RATIO).saturating_add(1024);
        let by_limit = clamp(max_out.saturating_sub(used as u64));
        let cap = by_ratio.min(by_limit);
        let first = if members == 0 { hint } else { last }.max(FIRST_ROOM);
        let res = decode_growing(&mut data, used, first, cap, |window| codec::inflate(body, window));
        let (n, took) = match res {
            Ok(r) => r,
            Err(DecErr::Corrupt) if by_limit < by_ratio => return Err(DecErr::TooBig),
            Err(e) => return Err(e),
        };
        if body.len() < took + 8 {
            return Err(DecErr::Truncated);
        }
        let want_crc = u32::from_le_bytes([body[took], body[took + 1], body[took + 2], body[took + 3]]);
        let want_len = u32::from_le_bytes([body[took + 4], body[took + 5], body[took + 6], body[took + 7]]);
        let have = crc_of(crc, &data[used..used + n], threads);
        if have != want_crc {
            return Err(DecErr::Crc);
        }
        if (n as u32) != want_len {
            return Err(DecErr::Length);
        }
        used += n;
        last = n;
        pos += h.len + took + 8;
        members += 1;
        if pos >= input.len() {
            break;
        }
        // what starts with the magic bytes is a member, and must be a good one; anything else is trailing garbage
        if input.len() - pos == 1 && input[pos] != 0 {
            return Err(DecErr::Truncated); // one byte cannot start a member, and gzip calls it a cut-off file
        }
        if input.len() - pos < 2 || input[pos] != 0x1f || input[pos + 1] != 0x8b {
            garbage = if input[pos..].iter().all(|&b| b == 0) { 2 } else { 1 };
            break;
        }
    }
    Ok(Decoded { data, len: used, garbage, mtime, name })
}

pub fn unzlib(input: &[u8], max_out: u64) -> Result<Decoded, DecErr> {
    let cap = input.len().saturating_mul(MOST_RATIO).saturating_add(1024).min(clamp(max_out));
    let mut data: Vec<u8> = Vec::new();
    let res = decode_growing(&mut data, 0, input.len().saturating_mul(4).max(FIRST_ROOM), cap, |window| {
        zip::decompress(input, window).map(|n| (n, input.len()))
    });
    match res {
        Ok((n, _)) => Ok(Decoded { data, len: n, garbage: 0, mtime: 0, name: None }),
        Err(DecErr::Corrupt) if clamp(max_out) < input.len().saturating_mul(MOST_RATIO).saturating_add(1024) => {
            Err(DecErr::TooBig)
        }
        Err(e) => Err(e),
    }
}

pub fn inflate_raw(input: &[u8], max_out: u64) -> Result<Decoded, DecErr> {
    let cap = input.len().saturating_mul(MOST_RATIO).saturating_add(1024).min(clamp(max_out));
    let mut data: Vec<u8> = Vec::new();
    let res = decode_growing(&mut data, 0, input.len().saturating_mul(4).max(FIRST_ROOM), cap, |window| {
        codec::inflate(input, window)
    });
    match res {
        Ok((n, took)) => {
            let garbage = if took < input.len() { 1 } else { 0 };
            Ok(Decoded { data, len: n, garbage, mtime: 0, name: None })
        }
        Err(DecErr::Corrupt) if clamp(max_out) < input.len().saturating_mul(MOST_RATIO).saturating_add(1024) => {
            Err(DecErr::TooBig)
        }
        Err(e) => Err(e),
    }
}

/// A `Source` over a slice.
struct MemSrc<'a> { d: &'a [u8], pos: usize }
impl<'a> crate::zstd::Source for MemSrc<'a> {
    fn fill(&mut self, _want: usize) -> usize { self.d.len() - self.pos }
    fn data(&self) -> &[u8] { &self.d[self.pos..] }
    fn consume(&mut self, n: usize) { self.pos += n; }
    fn offset(&self) -> u64 { self.pos as u64 }
}
struct VecSink<'a> { v: &'a mut Vec<u8> }
impl<'a> crate::zstd::Sink for VecSink<'a> {
    fn write(&mut self, d: &[u8]) -> Result<(), crate::zstd::ZError> { self.v.extend_from_slice(d); Ok(()) }
}

/// Zstandard (RFC 8878): all frames, checksums verified, window limit 128 MiB, output limited by --max-output.
pub fn unzstd(input: &[u8], max_out: u64) -> Result<Decoded, DecErr> {
    let mut o = crate::zstd::Opts::new();
    o.max_out = if max_out == u64::MAX { 0 } else { max_out };
    let mut out: Vec<u8> = Vec::new();
    let mut src = MemSrc { d: input, pos: 0 };
    let r = crate::zstd::decode(&mut src, &mut VecSink { v: &mut out }, &o);
    match r {
        Ok(_) => {
            let n = out.len();
            Ok(Decoded { data: out, len: n, garbage: 0, mtime: 0, name: None })
        }
        Err(crate::zstd::ZError::OutputLimit) => Err(DecErr::TooBig),
        Err(e) => Err(DecErr::Zstd(e.message())),
    }
}

pub fn decompress(input: &[u8], fmt: Format, crc: &Crc, threads: usize, max_out: u64) -> Result<Decoded, DecErr> {
    match fmt {
        Format::Gzip => gunzip(input, crc, threads, max_out),
        Format::Zlib => unzlib(input, max_out),
        Format::Raw => inflate_raw(input, max_out),
        Format::Zstd => unzstd(input, max_out),
    }
}

pub struct Params<'a> {
    pub level: u8,
    pub threads: usize,
    pub block: usize, // bytes per independent member; 0 means one member
    pub mtime: u32,
    pub name: Option<&'a [u8]>,
}

fn member(data: &[u8], p: &Params, crc: &Crc, with_name: bool, threads: usize) -> Vec<u8> {
    let body: Vec<u8>;
    let c: u32;
    if threads > 1 && data.len() >= PARALLEL_CRC_FROM {
        let (b, cc) = std::thread::scope(|s| {
            let h = s.spawn(|| crc_of(crc, data, threads - 1));
            let b = gzcore::deflate(data, p.level);
            (b, h.join().unwrap())
        });
        body = b;
        c = cc;
    } else {
        body = gzcore::deflate(data, p.level);
        c = crc.update(0, data);
    }
    let mut out = Vec::with_capacity(body.len() + 64);
    gzip::write_header(&mut out, p.level, p.mtime, if with_name { p.name } else { None });
    out.extend_from_slice(&body);
    gzip::write_trailer(&mut out, c, data.len() as u32);
    out
}

pub fn gzip_compress(data: &[u8], p: &Params, crc: &Crc) -> Vec<u8> {
    if p.threads <= 1 || p.block == 0 || data.len() <= p.block {
        return member(data, p, crc, true, p.threads);
    }
    let count = (data.len() + p.block - 1) / p.block;
    let workers = p.threads.min(count);
    let next = AtomicUsize::new(0);
    let pieces: Vec<Vec<(usize, Vec<u8>)>> = std::thread::scope(|s| {
        let mut handles = Vec::new();
        for _ in 0..workers {
            handles.push(s.spawn(|| {
                let mut mine: Vec<(usize, Vec<u8>)> = Vec::new();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= count {
                        break;
                    }
                    let from = i * p.block;
                    let to = (from + p.block).min(data.len());
                    mine.push((i, member(&data[from..to], p, crc, i == 0, 1)));
                }
                mine
            }));
        }
        let mut all = Vec::new();
        for h in handles {
            all.push(h.join().unwrap());
        }
        all
    });
    let mut slots: Vec<Vec<u8>> = Vec::new();
    for _ in 0..count {
        slots.push(Vec::new());
    }
    for list in pieces {
        for (i, v) in list {
            slots[i] = v;
        }
    }
    let mut out = Vec::with_capacity(slots.iter().map(|v| v.len()).sum());
    for v in slots {
        out.extend_from_slice(&v);
    }
    out
}

pub fn compress(data: &[u8], fmt: Format, p: &Params, crc: &Crc) -> Vec<u8> {
    match fmt {
        Format::Gzip => gzip_compress(data, p, crc),
        Format::Zlib => gzcore::zlib(data, p.level),
        Format::Raw => gzcore::deflate(data, p.level),
        Format::Zstd => Vec::new(), // refused earlier: gz decodes Zstandard but does not encode it
    }
}
