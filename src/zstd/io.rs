// What the decoder needs from its surroundings, so that it does not depend on any other module of the program:
// a byte source with look-ahead, a sink for decoded bytes, and the errors. `Reader` is a ready-made source over `std::io::Read`.
use std::io::Read;

pub enum ZError {
    Format,                // not a Zstandard frame
    Corrupt(&'static str), // data that breaks the format
    Truncated,             // input ended too early
    Memory(u64),           // the frame needs a window of this many bytes, more than the limit
    OutputLimit,           // more output than --max-output allows
    Sink,                  // the consumer of the output gave up
}

impl ZError {
    pub fn message(&self) -> String {
        match self {
            ZError::Format => "unsupported format: not a Zstandard frame".to_string(),
            ZError::Corrupt(why) => format!("Compressed data is corrupt ({})", why),
            ZError::Truncated => "unexpected end of file".to_string(),
            ZError::Memory(n) => format!("Frame requires too much memory for decoding (window of {} MiB); raise the limit with --long=NN or --memory=SIZE", (n + (1 << 20) - 1) >> 20),
            ZError::OutputLimit => "Output size limit reached".to_string(),
            ZError::Sink => "Cannot write the output".to_string(),
        }
    }
}

/// Where decoded bytes go.
pub trait Sink {
    fn write(&mut self, data: &[u8]) -> Result<(), ZError>;
    fn finish(&mut self) -> Result<(), ZError> { Ok(()) }
}

/// A byte source with look-ahead: `fill(n)` makes at least n bytes available (fewer only at the end of the input).
pub trait Source {
    fn fill(&mut self, want: usize) -> usize;
    fn data(&self) -> &[u8];
    fn consume(&mut self, n: usize);
    /// Offset in the whole input of the next unread byte.
    fn offset(&self) -> u64;
}

pub struct Reader {
    rd: Box<dyn Read + Send>,
    buf: Vec<u8>,
    pos: usize,
    end: usize,
    eof: bool,
    base: u64,
}

impl Reader {
    pub fn new(rd: Box<dyn Read + Send>) -> Reader { Reader { rd, buf: Vec::new(), pos: 0, end: 0, eof: false, base: 0 } }
}

impl Source for Reader {
    fn fill(&mut self, want: usize) -> usize {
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
            let k = self.rd.read(&mut self.buf[self.end..]).unwrap_or(0);
            if k == 0 { self.eof = true; } else { self.end += k; }
        }
        self.end - self.pos
    }
    fn data(&self) -> &[u8] { &self.buf[self.pos..self.end] }
    fn consume(&mut self, n: usize) { self.pos += n; }
    fn offset(&self) -> u64 { self.base + self.pos as u64 }
}
