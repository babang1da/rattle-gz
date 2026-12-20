// The .xz format (stream, block, index), LZMA2, LZMA1 and the filters. Written from the public format description.
pub mod check;
pub mod container;
pub mod enc;
pub mod filters;
pub mod lzma;

use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;

pub enum XzError {
    Format,                 // not an xz (or lzma) file
    Corrupt(&'static str),  // data that breaks the format
    Truncated,              // input ended too early
    Unsupported(&'static str),
    Memory(u64),            // decoder needs this many bytes, more than the limit
    OutputLimit,            // more output than --max-output allows
    Sink,                   // the consumer of the output gave up (write error, extraction refused)
}

impl XzError {
    pub fn message(&self) -> String {
        match self {
            XzError::Format => "File format not recognized".to_string(),
            XzError::Corrupt(why) => format!("Compressed data is corrupt ({})", why),
            XzError::Truncated => "Unexpected end of input".to_string(),
            XzError::Unsupported(what) => format!("Unsupported options ({})", what),
            XzError::Memory(n) => format!("Memory usage limit reached (needs {} MiB)", (n + (1 << 20) - 1) >> 20),
            XzError::OutputLimit => "Output size limit reached".to_string(),
            XzError::Sink => "Cannot write the output".to_string(),
        }
    }
}

/// Where decoded bytes go.
pub trait Sink {
    fn write(&mut self, data: &[u8]) -> Result<(), XzError>;
    fn finish(&mut self) -> Result<(), XzError> { Ok(()) }
}

/// A byte source with look-ahead: `fill(n)` makes at least n bytes available (fewer only at the end of the input).
pub struct Input {
    rd: Option<Box<dyn Read + Send>>,
    buf: Vec<u8>,
    pos: usize,
    end: usize,
    eof: bool,
    base: u64,
    file: bool,
}

impl Input {
    pub fn from_reader(r: Box<dyn Read + Send>) -> Input { Input { rd: Some(r), buf: Vec::new(), pos: 0, end: 0, eof: false, base: 0, file: false } }
    pub fn from_file(f: std::fs::File) -> Input { let mut i = Input::from_reader(Box::new(f)); i.file = true; i }
    pub fn from_vec(v: Vec<u8>) -> Input {
        let n = v.len();
        Input { rd: None, buf: v, pos: 0, end: n, eof: true, base: 0, file: false }
    }
    pub fn fill(&mut self, want: usize) -> usize {
        if self.end - self.pos >= want || self.eof { return self.end - self.pos; }
        if self.pos > 0 {
            self.buf.copy_within(self.pos..self.end, 0);
            self.base += self.pos as u64;
            self.end -= self.pos;
            self.pos = 0;
        }
        let target = if want > (1 << 18) { want } else { 1 << 18 };
        if self.buf.len() < target { self.buf.resize(target, 0); }
        while self.end < want && !self.eof {
            let k = match &mut self.rd { Some(r) => r.read(&mut self.buf[self.end..]).unwrap_or(0), None => 0 };
            if k == 0 { self.eof = true; } else { self.end += k; }
        }
        self.end - self.pos
    }
    pub fn is_file_backed(&self) -> bool { self.rd.is_some() && self.file }
    pub fn data(&self) -> &[u8] { &self.buf[self.pos..self.end] }
    pub fn consume(&mut self, n: usize) { self.pos += n; }
    /// Takes back the last `n` consumed bytes (only valid right after `consume`, before the next `fill`).
    pub fn unconsume(&mut self, n: usize) { self.pos -= if n > self.pos { self.pos } else { n }; }
    /// Offset in the whole input of the next unread byte.
    pub fn offset(&self) -> u64 { self.base + self.pos as u64 }
}

pub struct Opts {
    pub mem_limit: u64,  // 0 = none
    pub max_out: u64,    // 0 = none
    pub threads: usize,
    pub single_stream: bool,
    pub ignore_check: bool,
}

impl Opts {
    pub fn new() -> Opts { Opts { mem_limit: 0, max_out: 0, threads: 1, single_stream: false, ignore_check: false } }
}

pub struct StreamInfo {
    pub check: u8,
    pub blocks: u64,
    pub compressed: u64,   // the whole stream: header, blocks, index, footer
    pub uncompressed: u64,
    pub padding: u64,      // stream padding after it
    pub max_dict: u64,
    pub offset: u64,       // where the stream starts in the file (only set by the tail scan)
    pub records: Vec<(u64, u64)>, // (unpadded size, uncompressed size) of each block (only set by the tail scan)
}

pub struct Report {
    pub streams: Vec<StreamInfo>,
    pub warnings: Vec<String>,
    pub out_bytes: u64,
}

/// Where an archive can be read at random: memory or a file (reopened per reader, so threads do not share an offset).
#[derive(Clone)]
pub enum Src { Mem(Arc<Vec<u8>>), Path(String) }

impl Src {
    pub fn read_at(&self, off: u64, n: usize) -> Result<Vec<u8>, XzError> {
        match self {
            Src::Mem(v) => {
                let end = off.checked_add(n as u64).ok_or(XzError::Truncated)?;
                if end > v.len() as u64 { return Err(XzError::Truncated); }
                Ok(v[off as usize..end as usize].to_vec())
            }
            Src::Path(p) => {
                let mut f = std::fs::File::open(p).map_err(|_| XzError::Truncated)?;
                f.seek(SeekFrom::Start(off)).map_err(|_| XzError::Truncated)?;
                let mut b = vec![0u8; n];
                f.read_exact(&mut b).map_err(|_| XzError::Truncated)?;
                Ok(b)
            }
        }
    }
}

/// A reader over the bytes `pos..end` of a `Src`.
pub struct RangeReader { pub src: Src, pub f: Option<std::fs::File>, pub pos: u64, pub end: u64 }

impl Read for RangeReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.end { return Ok(0); }
        let want = if ((self.end - self.pos) as u128) < buf.len() as u128 { (self.end - self.pos) as usize } else { buf.len() };
        match &self.src {
            Src::Mem(v) => {
                let s = self.pos as usize;
                if s + want > v.len() { return Ok(0); }
                buf[..want].copy_from_slice(&v[s..s + want]);
            }
            Src::Path(p) => {
                if self.f.is_none() { self.f = Some(std::fs::File::open(p)?); }
                if let Some(f) = &mut self.f {
                    f.seek(SeekFrom::Start(self.pos))?;
                    let k = f.read(&mut buf[..want])?;
                    self.pos += k as u64;
                    return Ok(k);
                }
            }
        }
        self.pos += want as u64;
        Ok(want)
    }
}
