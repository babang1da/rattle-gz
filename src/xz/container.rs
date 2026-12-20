// The .xz container: stream header, blocks, index, stream footer, concatenated streams and stream padding.
use super::check::{self, Check, Crc32Tab};
use super::filters::{self, FilterSink, FilterSpec};
use super::lzma::{self, Lzma2};
use super::{Input, Opts, Report, Sink, StreamInfo, XzError};

const MAGIC: [u8; 6] = [0xfd, b'7', b'z', b'X', b'Z', 0x00];

/// Reads a variable length integer (up to 9 bytes). None when it is malformed or runs off the end.
pub fn varint(d: &[u8], pos: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    let mut i = 0usize;
    while i < 9 {
        if *pos >= d.len() { return None; }
        let b = d[*pos];
        *pos += 1;
        v |= ((b & 0x7f) as u64) << (7 * i);
        if b & 0x80 == 0 {
            if b == 0 && i > 0 { return None; }
            return Some(v);
        }
        i += 1;
    }
    None
}

pub struct BlockHeader {
    pub size: usize,
    pub comp: Option<u64>,
    pub uncomp: Option<u64>,
    pub filters: Vec<FilterSpec>, // everything before LZMA2
    pub dict: u64,                // the LZMA2 dictionary size
}

pub fn parse_block_header(h: &[u8], crc: &Crc32Tab) -> Result<BlockHeader, XzError> {
    let n = h.len();
    if n < 8 || n % 4 != 0 { return Err(XzError::Corrupt("block header size")); }
    let want = u32::from_le_bytes([h[n - 4], h[n - 3], h[n - 2], h[n - 1]]);
    if crc.update(0, &h[..n - 4]) != want { return Err(XzError::Corrupt("block header CRC32")); }
    let flags = h[1];
    if flags & 0x3c != 0 { return Err(XzError::Unsupported("block header flags")); }
    let nf = (flags & 3) as usize + 1;
    let mut pos = 2usize;
    let end = n - 4;
    let mut comp = None;
    let mut uncomp = None;
    if flags & 0x40 != 0 {
        let v = varint(&h[..end], &mut pos).ok_or(XzError::Corrupt("block header sizes"))?;
        if v == 0 { return Err(XzError::Corrupt("block header sizes")); }
        comp = Some(v);
    }
    if flags & 0x80 != 0 {
        uncomp = Some(varint(&h[..end], &mut pos).ok_or(XzError::Corrupt("block header sizes"))?);
    }
    let mut fs: Vec<FilterSpec> = Vec::new();
    let mut dict = 0u64;
    for k in 0..nf {
        let id = varint(&h[..end], &mut pos).ok_or(XzError::Corrupt("filter flags"))?;
        let ps = varint(&h[..end], &mut pos).ok_or(XzError::Corrupt("filter flags"))? as usize;
        if ps > end - pos { return Err(XzError::Corrupt("filter properties")); }
        let props = h[pos..pos + ps].to_vec();
        pos += ps;
        let last = k + 1 == nf;
        if id == filters::ID_LZMA2 {
            if !last { return Err(XzError::Corrupt("LZMA2 is not the last filter")); }
            if props.len() != 1 { return Err(XzError::Corrupt("LZMA2 properties")); }
            dict = lzma::lzma2_dict_size(props[0]).ok_or(XzError::Corrupt("LZMA2 dictionary size"))?;
        } else if filters::is_filter_id(id) {
            if last { return Err(XzError::Corrupt("the last filter is not LZMA2")); }
            let f = FilterSpec { id, props };
            filters::check_props(&f)?;
            fs.push(f);
        } else {
            return Err(XzError::Unsupported("filter id"));
        }
    }
    if dict == 0 { return Err(XzError::Corrupt("no LZMA2 filter")); }
    for i in pos..end { if h[i] != 0 { return Err(XzError::Corrupt("block header padding")); } }
    Ok(BlockHeader { size: n, comp, uncomp, filters: fs, dict })
}

struct CheckSink<'a> {
    check: Check,
    n: u64,
    max: u64,   // bytes allowed in all, 0 = no limit
    base: u64,  // bytes written before this block
    inner: &'a mut dyn Sink,
}

impl<'a> Sink for CheckSink<'a> {
    fn write(&mut self, d: &[u8]) -> Result<(), XzError> {
        self.check.update(d);
        self.n += d.len() as u64;
        if self.max != 0 && self.base + self.n > self.max { return Err(XzError::OutputLimit); }
        self.inner.write(d)
    }
}

fn with_filters(fs: &[FilterSpec], sink: &mut dyn Sink, run: &mut dyn FnMut(&mut dyn Sink) -> Result<(), XzError>) -> Result<(), XzError> {
    match fs.split_first() {
        None => run(sink),
        Some((f, rest)) => {
            let mut fsink = FilterSink::new(f, sink)?;
            with_filters(rest, &mut fsink, run)?;
            fsink.finish()
        }
    }
}

pub struct BlockResult { pub unpadded: u64, pub uncompressed: u64 }

/// Decodes one block whose header (already parsed) starts at the input's current offset, including its
/// padding and check field. `out_before` is the number of bytes written to the sink so far (for --max-output).
pub fn decode_block(inp: &mut Input, hdr: &BlockHeader, check_id: u8, opts: &Opts, sink: &mut dyn Sink, out_before: u64, warn_unsupported: bool) -> Result<BlockResult, XzError> {
    let _ = warn_unsupported;
    if opts.mem_limit != 0 {
        let need = hdr.dict + lzma::probs_bytes(4, 0);
        if need > opts.mem_limit { return Err(XzError::Memory(need)); }
    }
    let start = inp.offset();
    inp.consume(hdr.size);
    let dict = if hdr.dict > usize::MAX as u64 { usize::MAX } else { hdr.dict as usize };
    let mut dec = Lzma2::new(dict);
    let mut cs = CheckSink { check: Check::new(check_id), n: 0, max: opts.max_out, base: out_before, inner: sink };
    {
        let mut run = |s: &mut dyn Sink| -> Result<(), XzError> { dec.decode_stream(inp, s) };
        with_filters(&hdr.filters, &mut cs, &mut run)?;
    }
    let comp = inp.offset() - start - hdr.size as u64;
    if let Some(c) = hdr.comp { if c != comp { return Err(XzError::Corrupt("block compressed size differs from its header")); } }
    if let Some(u) = hdr.uncomp { if u != cs.n { return Err(XzError::Corrupt("block uncompressed size differs from its header")); } }
    // block padding up to a multiple of four, then the check
    let pad = ((4 - ((hdr.size as u64 + comp) % 4)) % 4) as usize;
    let csz = check::check_size(check_id);
    let n = inp.fill(pad + csz);
    if n < pad + csz { return Err(XzError::Truncated); }
    {
        let d = inp.data();
        for i in 0..pad { if d[i] != 0 { return Err(XzError::Corrupt("block padding")); } }
        if check::check_supported(check_id) && !opts.ignore_check && check_id != 0 {
            let want = cs.check.finish();
            if want.as_slice() != &d[pad..pad + csz] { return Err(XzError::Corrupt("integrity check mismatch")); }
        }
    }
    inp.consume(pad + csz);
    Ok(BlockResult { unpadded: hdr.size as u64 + comp + csz as u64, uncompressed: cs.n })
}

struct Cursor<'a> { inp: &'a mut Input, crc: &'a Crc32Tab, c: u32, used: u64 }

impl<'a> Cursor<'a> {
    fn byte(&mut self) -> Result<u8, XzError> {
        if self.inp.fill(1) < 1 { return Err(XzError::Truncated); }
        let b = self.inp.data()[0];
        self.c = self.crc.update(self.c, &[b]);
        self.inp.consume(1);
        self.used += 1;
        Ok(b)
    }
    fn varint(&mut self) -> Result<u64, XzError> {
        let mut v = 0u64;
        for i in 0..9usize {
            let b = self.byte()?;
            v |= ((b & 0x7f) as u64) << (7 * i);
            if b & 0x80 == 0 {
                if b == 0 && i > 0 { return Err(XzError::Corrupt("index")); }
                return Ok(v);
            }
        }
        Err(XzError::Corrupt("index"))
    }
}

/// Decodes all streams of `inp` into `sink`. Returns what was seen.
pub fn decode_xz(inp: &mut Input, sink: &mut dyn Sink, opts: &Opts) -> Result<Report, XzError> {
    let crc = Crc32Tab::new();
    let mut rep = Report { streams: Vec::new(), warnings: Vec::new(), out_bytes: 0 };
    let mut padding = 0u64;
    loop {
        // stream padding (zero words) between streams; the first stream has none
        if !rep.streams.is_empty() {
            if opts.single_stream { break; }
            loop {
                let n = inp.fill(4);
                if n == 0 { break; }
                if n < 4 {
                    if inp.data().iter().all(|b| *b == 0) { return Err(XzError::Corrupt("stream padding is not a multiple of four bytes")); }
                    return Err(XzError::Format);
                }
                if inp.data()[..4] == [0, 0, 0, 0] { inp.consume(4); padding += 4; } else { break; }
            }
            if inp.fill(1) == 0 {
                if let Some(s) = rep.streams.last_mut() { s.padding = padding; }
                break;
            }
            if let Some(s) = rep.streams.last_mut() { s.padding = padding; }
            padding = 0;
        }
        let n = inp.fill(12);
        if n < 12 {
            if n == 0 { return Err(if rep.streams.is_empty() { XzError::Format } else { XzError::Truncated }); }
            let d = inp.data();
            let k = if n < 6 { n } else { 6 };
            return Err(if d[..k] == MAGIC[..k] { XzError::Truncated } else { XzError::Format });
        }
        let sh: Vec<u8> = inp.data()[..12].to_vec();
        if sh[..6] != MAGIC { return Err(XzError::Format); }
        if crc.update(0, &sh[6..8]) != u32::from_le_bytes([sh[8], sh[9], sh[10], sh[11]]) { return Err(XzError::Corrupt("stream header CRC32")); }
        if sh[6] != 0 || sh[7] & 0xf0 != 0 { return Err(XzError::Unsupported("stream flags")); }
        let check_id = sh[7] & 0x0f;
        if !check::check_supported(check_id) {
            rep.warnings.push("Unsupported type of integrity check; not verifying file integrity".to_string());
        }
        let stream_start = inp.offset();
        inp.consume(12);
        let mut records: Vec<(u64, u64)> = Vec::new();
        let mut max_dict = 0u64;
        loop {
            if inp.fill(1) < 1 { return Err(XzError::Truncated); }
            let b0 = inp.data()[0];
            if b0 == 0 { break; }
            let hs = (b0 as usize + 1) * 4;
            if inp.fill(hs) < hs { return Err(XzError::Truncated); }
            let hdr = parse_block_header(&inp.data()[..hs], &crc)?;
            if hdr.dict > max_dict { max_dict = hdr.dict; }
            let r = decode_block(inp, &hdr, check_id, opts, sink, rep.out_bytes, true)?;
            rep.out_bytes += r.uncompressed;
            records.push((r.unpadded, r.uncompressed));
        }
        // index
        let idx_start = inp.offset();
        let mut cur = Cursor { inp: &mut *inp, crc: &crc, c: 0, used: 0 };
        cur.byte()?; // the 0x00 indicator
        let count = cur.varint()?;
        if count != records.len() as u64 { return Err(XzError::Corrupt("index record count")); }
        for r in records.iter() {
            let up = cur.varint()?;
            let un = cur.varint()?;
            if up != r.0 || un != r.1 { return Err(XzError::Corrupt("index record differs from the block")); }
        }
        while cur.used % 4 != 0 {
            if cur.byte()? != 0 { return Err(XzError::Corrupt("index padding")); }
        }
        let c = cur.c;
        let want = {
            if cur.inp.fill(4) < 4 { return Err(XzError::Truncated); }
            let d = cur.inp.data();
            u32::from_le_bytes([d[0], d[1], d[2], d[3]])
        };
        if c != want { return Err(XzError::Corrupt("index CRC32")); }
        inp.consume(4);
        let index_size = inp.offset() - idx_start;
        // footer
        if inp.fill(12) < 12 { return Err(XzError::Truncated); }
        let f: Vec<u8> = inp.data()[..12].to_vec();
        if crc.update(0, &f[4..10]) != u32::from_le_bytes([f[0], f[1], f[2], f[3]]) { return Err(XzError::Corrupt("stream footer CRC32")); }
        let back = (u32::from_le_bytes([f[4], f[5], f[6], f[7]]) as u64 + 1) * 4;
        if back != index_size { return Err(XzError::Corrupt("backward size")); }
        if f[8..10] != sh[6..8] { return Err(XzError::Corrupt("stream footer flags differ from the header")); }
        if f[10] != b'Y' || f[11] != b'Z' { return Err(XzError::Corrupt("stream footer magic")); }
        inp.consume(12);
        let mut unc = 0u64;
        let mut cmp = 12 + index_size + 12;
        for r in records.iter() { unc += r.1; cmp += (r.0 + 3) & !3u64; }
        rep.streams.push(StreamInfo { check: check_id, blocks: records.len() as u64, compressed: cmp, uncompressed: unc, padding: 0, max_dict, offset: 0, records: Vec::new() });
        let _ = stream_start;
    }
    sink.finish()?;
    Ok(rep)
}

/// Reads the structure of the streams of a whole file from the tail (footers and indexes), without decoding.
pub fn list_streams(data: &[u8]) -> Result<Vec<StreamInfo>, XzError> {
    let crc = Crc32Tab::new();
    let mut end = data.len();
    let mut out: Vec<StreamInfo> = Vec::new();
    let mut padding = 0u64;
    if end == 0 { return Err(XzError::Format); }
    while end > 0 {
        while end >= 4 && data[end - 4..end] == [0, 0, 0, 0] { end -= 4; padding += 4; }
        if end == 0 { return Err(XzError::Format); }
        if end < 24 { return Err(if padding == 0 && data[..end] != MAGIC[..if end < 6 { end } else { 6 }] { XzError::Format } else { XzError::Truncated }); }
        let f = &data[end - 12..end];
        if f[10] != b'Y' || f[11] != b'Z' { return Err(XzError::Format); }
        if crc.update(0, &f[4..10]) != u32::from_le_bytes([f[0], f[1], f[2], f[3]]) { return Err(XzError::Corrupt("stream footer CRC32")); }
        let back = (u32::from_le_bytes([f[4], f[5], f[6], f[7]]) as usize + 1) * 4;
        if back > end - 12 - 12 { return Err(XzError::Corrupt("backward size")); }
        let idx = &data[end - 12 - back..end - 12];
        if idx[0] != 0 { return Err(XzError::Corrupt("index")); }
        let want = u32::from_le_bytes([idx[back - 4], idx[back - 3], idx[back - 2], idx[back - 1]]);
        if crc.update(0, &idx[..back - 4]) != want { return Err(XzError::Corrupt("index CRC32")); }
        let mut pos = 1usize;
        let body = &idx[..back - 4];
        let count = varint(body, &mut pos).ok_or(XzError::Corrupt("index"))?;
        let mut sum_padded = 0u64;
        let mut unc = 0u64;
        let mut recs: Vec<(u64, u64)> = Vec::new();
        for _ in 0..count {
            let up = varint(body, &mut pos).ok_or(XzError::Corrupt("index"))?;
            let un = varint(body, &mut pos).ok_or(XzError::Corrupt("index"))?;
            recs.push((up, un));
            sum_padded = sum_padded.saturating_add((up.saturating_add(3)) & !3u64);
            unc = unc.saturating_add(un);
        }
        let total = sum_padded + 12 + back as u64 + 12;
        if total > end as u64 { return Err(XzError::Corrupt("index sizes exceed the file")); }
        let start = end - total as usize;
        let sh = &data[start..start + 12];
        if sh[..6] != MAGIC { return Err(XzError::Format); }
        if crc.update(0, &sh[6..8]) != u32::from_le_bytes([sh[8], sh[9], sh[10], sh[11]]) { return Err(XzError::Corrupt("stream header CRC32")); }
        if sh[6..8] != f[8..10] { return Err(XzError::Corrupt("stream footer flags differ from the header")); }
        out.push(StreamInfo { check: sh[7] & 0xf, blocks: count, compressed: total, uncompressed: unc, padding, max_dict: 0, offset: start as u64, records: recs });
        padding = 0;
        end = start;
    }
    out.reverse();
    Ok(out)
}

struct VecSink { v: Vec<u8> }
impl Sink for VecSink {
    fn write(&mut self, d: &[u8]) -> Result<(), XzError> { self.v.extend_from_slice(d); Ok(()) }
}

struct Job { off: usize, check: u8, unpadded: u64, uncompressed: u64 }

fn run_job(data: &[u8], j: &Job, opts: &Opts, crc: &Crc32Tab) -> Result<Vec<u8>, XzError> {
    let end = j.off + ((j.unpadded as usize + 3) & !3usize);
    if end > data.len() { return Err(XzError::Truncated); }
    let mut inp = Input::from_vec(data[j.off..end].to_vec());
    if inp.fill(1) < 1 { return Err(XzError::Truncated); }
    let hs = (inp.data()[0] as usize + 1) * 4;
    if inp.fill(hs) < hs { return Err(XzError::Truncated); }
    let hdr = parse_block_header(&inp.data()[..hs], crc)?;
    let mut sink = VecSink { v: Vec::with_capacity(if j.uncompressed < (1 << 31) { j.uncompressed as usize } else { 0 }) };
    let o = Opts { mem_limit: opts.mem_limit, max_out: 0, threads: 1, single_stream: false, ignore_check: opts.ignore_check };
    let r = decode_block(&mut inp, &hdr, j.check, &o, &mut sink, 0, false)?;
    if r.unpadded != j.unpadded || r.uncompressed != j.uncompressed { return Err(XzError::Corrupt("block differs from the index")); }
    Ok(sink.v)
}

/// Like `decode_xz` for a whole file in memory, decoding the blocks of multi-block streams on `opts.threads` threads.
/// Falls back to the sequential decoder (which also gives the exact error) when the structure cannot be read from the tail.
pub fn decode_xz_parallel(data: Vec<u8>, sink: &mut dyn Sink, opts: &Opts) -> Result<Report, XzError> {
    let streams = match list_streams(&data) { Ok(s) => s, Err(_) => return decode_xz(&mut Input::from_vec(data), sink, opts) };
    let blocks: u64 = streams.iter().map(|s| s.blocks).sum();
    if blocks < 2 || opts.threads < 2 || opts.single_stream { return decode_xz(&mut Input::from_vec(data), sink, opts); }
    let crc = Crc32Tab::new();
    let mut jobs: Vec<Job> = Vec::new();
    let mut rep = Report { streams: Vec::new(), warnings: Vec::new(), out_bytes: 0 };
    for s in streams.iter() {
        if !check::check_supported(s.check) {
            rep.warnings.push("Unsupported type of integrity check; not verifying file integrity".to_string());
        }
        let mut off = s.offset as usize + 12;
        for r in s.records.iter() {
            jobs.push(Job { off, check: s.check, unpadded: r.0, uncompressed: r.1 });
            off += (r.0 as usize + 3) & !3usize;
        }
    }
    let mut threads = opts.threads;
    if opts.mem_limit != 0 {
        let per = 1u64 << 20;
        let fit = (opts.mem_limit / per) as usize;
        if fit < threads { threads = if fit < 1 { 1 } else { fit }; }
    }
    let batch = threads * 2;
    let mut next = 0usize;
    while next < jobs.len() {
        let end = if next + batch < jobs.len() { next + batch } else { jobs.len() };
        let slice = &jobs[next..end];
        let claim = std::sync::atomic::AtomicUsize::new(0);
        let results: Vec<Result<Vec<u8>, XzError>> = std::thread::scope(|sc| {
            let mut hs = Vec::new();
            for _ in 0..threads {
                let claim = &claim;
                let dref = &data;
                let crc = &crc;
                hs.push(sc.spawn(move || {
                    let mut mine: Vec<(usize, Result<Vec<u8>, XzError>)> = Vec::new();
                    loop {
                        let k = claim.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        if k >= slice.len() { break; }
                        mine.push((k, run_job(dref, &slice[k], opts, crc)));
                    }
                    mine
                }));
            }
            let mut all: Vec<(usize, Result<Vec<u8>, XzError>)> = Vec::new();
            for h in hs { for x in h.join().unwrap() { all.push(x); } }
            all.sort_by_key(|x| x.0);
            all.into_iter().map(|x| x.1).collect()
        });
        for r in results {
            let v = r?;
            rep.out_bytes += v.len() as u64;
            if opts.max_out != 0 && rep.out_bytes > opts.max_out { return Err(XzError::OutputLimit); }
            sink.write(&v)?;
        }
        next = end;
    }
    sink.finish()?;
    rep.streams = streams;
    Ok(rep)
}
