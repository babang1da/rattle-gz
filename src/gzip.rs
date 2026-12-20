// The gzip member format (RFC 1952): header, trailer.

pub const FHCRC: u8 = 2;
pub const FEXTRA: u8 = 4;
pub const FNAME: u8 = 8;
pub const FCOMMENT: u8 = 16;

pub struct Header {
    pub len: usize,          // bytes the header takes
    pub mtime: u32,
    pub name: Option<Vec<u8>>,
}

pub enum HeaderError {
    NotGzip,
    Method,
    Flags(u8),
    Truncated,
    BadHeaderCrc,
}

/// Parses the header at the start of `d`. `crc` computes CRC-32 for the optional FHCRC check.
pub fn parse_header(d: &[u8], crc: &crate::crc32::Crc) -> Result<Header, HeaderError> {
    if d.len() < 2 || d[0] != 0x1f || d[1] != 0x8b {
        return Err(HeaderError::NotGzip);
    }
    if d.len() < 10 {
        return Err(HeaderError::Truncated);
    }
    if d[2] != 8 {
        return Err(HeaderError::Method);
    }
    let flg = d[3];
    if flg & 0xe0 != 0 {
        return Err(HeaderError::Flags(flg));
    }
    let mtime = u32::from_le_bytes([d[4], d[5], d[6], d[7]]);
    let mut p = 10usize;
    if flg & FEXTRA != 0 {
        if d.len() < p + 2 {
            return Err(HeaderError::Truncated);
        }
        let xlen = d[p] as usize + 256 * d[p + 1] as usize;
        p += 2;
        if d.len() < p + xlen {
            return Err(HeaderError::Truncated);
        }
        p += xlen;
    }
    let mut name = None;
    if flg & FNAME != 0 {
        let start = p;
        while p < d.len() && d[p] != 0 {
            p += 1;
        }
        if p >= d.len() {
            return Err(HeaderError::Truncated);
        }
        name = Some(d[start..p].to_vec());
        p += 1;
    }
    if flg & FCOMMENT != 0 {
        while p < d.len() && d[p] != 0 {
            p += 1;
        }
        if p >= d.len() {
            return Err(HeaderError::Truncated);
        }
        p += 1;
    }
    if flg & FHCRC != 0 {
        if d.len() < p + 2 {
            return Err(HeaderError::Truncated);
        }
        let want = d[p] as u32 + 256 * d[p + 1] as u32;
        let have = crc.update(0, &d[..p]) & 0xffff;
        if want != have {
            return Err(HeaderError::BadHeaderCrc);
        }
        p += 2;
    }
    Ok(Header { len: p, mtime, name })
}

/// Appends a member header. `level` picks the XFL byte as gzip does (2 for -9, 4 for -1).
pub fn write_header(out: &mut Vec<u8>, level: u8, mtime: u32, name: Option<&[u8]>) {
    let flg = if name.is_some() { FNAME } else { 0 };
    let xfl = if level >= 9 { 2 } else if level == 1 { 4 } else { 0 };
    out.extend_from_slice(&[0x1f, 0x8b, 8, flg]);
    out.extend_from_slice(&mtime.to_le_bytes());
    out.push(xfl);
    out.push(3); // OS: Unix
    if let Some(n) = name {
        out.extend_from_slice(n);
        out.push(0);
    }
}

pub fn write_trailer(out: &mut Vec<u8>, crc: u32, isize_mod: u32) {
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&isize_mod.to_le_bytes());
}
