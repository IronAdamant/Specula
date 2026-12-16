//! A gzip container (RFC 1952), one member: its header read and checked, the raw DEFLATE inside
//! inflated by `specula_core::deflate`, and the trailer's CRC-32 (`specula_core::checksum`) and
//! length held against what came out.

use specula_core::checksum::crc32;
use specula_core::deflate;

use super::Error;

/// The most bytes a member may inflate to: a shape target is at most a few hundred kilobytes of
/// text, so 64 MiB is far past any and stops a file made to inflate without end.
pub const MAX_OUT: usize = 64 << 20;

const FHCRC: u8 = 2;
const FEXTRA: u8 = 4;
const FNAME: u8 = 8;
const FCOMMENT: u8 = 16;
const RESERVED: u8 = 0xE0;

fn short(at: usize, len: usize) -> Error {
    Error::new("gzip_truncated", format!("the file ends at byte {len}, inside its header or trailer (at {at})"), &[("offset", at as f64), ("length", len as f64)])
}

/// The bytes one gzip member holds, at most `max_out` of them.
pub fn gunzip(bytes: &[u8], max_out: usize) -> Result<Vec<u8>, Error> {
    let len = bytes.len();
    if len < 18 {
        return Err(short(len, len));
    }
    if bytes[0] != 0x1f || bytes[1] != 0x8b {
        return Err(Error::new("gzip_magic", format!("the first bytes are {:#04x} {:#04x}, not 0x1f 0x8b", bytes[0], bytes[1]), &[("byte0", f64::from(bytes[0])), ("byte1", f64::from(bytes[1]))]));
    }
    if bytes[2] != 8 {
        return Err(Error::new("gzip_method", format!("compression method {} (8, DEFLATE, is read)", bytes[2]), &[("method", f64::from(bytes[2]))]));
    }
    let flags = bytes[3];
    if flags & RESERVED != 0 {
        return Err(Error::new("gzip_flags", format!("reserved flag bits set ({flags:#04x})"), &[("flags", f64::from(flags))]));
    }
    // MTIME (4), XFL, OS.
    let mut at = 10;
    if flags & FEXTRA != 0 {
        let x = bytes.get(at..at + 2).ok_or_else(|| short(at, len))?;
        at += 2 + usize::from(u16::from_le_bytes([x[0], x[1]]));
    }
    for flag in [FNAME, FCOMMENT] {
        if flags & flag != 0 {
            let end = bytes.get(at..).and_then(|rest| rest.iter().position(|&b| b == 0)).ok_or_else(|| short(at, len))?;
            at += end + 1;
        }
    }
    if flags & FHCRC != 0 {
        let x = bytes.get(at..at + 2).ok_or_else(|| short(at, len))?;
        let stored = u16::from_le_bytes([x[0], x[1]]);
        let made = (crc32(&bytes[..at]) & 0xffff) as u16;
        if stored != made {
            return Err(Error::new("gzip_header_crc", format!("the header's CRC-16 is {stored:#06x}; its bytes give {made:#06x}"), &[("stored", f64::from(stored)), ("made", f64::from(made))]));
        }
        at += 2;
    }
    if at + 8 > len {
        return Err(short(at, len));
    }
    let trailer = &bytes[len - 8..];
    let crc = u32::from_le_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
    let size = u32::from_le_bytes([trailer[4], trailer[5], trailer[6], trailer[7]]);
    let out = deflate::decompress_with_limit(&bytes[at..len - 8], max_out)
        .map_err(|e| Error::new("gzip_inflate", e.message, &[("offset", at as f64), ("limit", max_out as f64)]))?;
    let made = crc32(&out);
    if made != crc {
        return Err(Error::new(
            "gzip_crc",
            format!("the trailer's CRC-32 is {crc:#010x}; the {} bytes inflated give {made:#010x} (a damaged file, or more than one member)", out.len()),
            &[("stored", f64::from(crc)), ("made", f64::from(made)), ("bytes", out.len() as f64)],
        ));
    }
    if size != out.len() as u32 {
        return Err(Error::new("gzip_length", format!("the trailer says {size} bytes (mod 2^32); {} came out", out.len()), &[("stored", f64::from(size)), ("bytes", out.len() as f64)]));
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A gzip member made here: a header with the flags asked for, DEFLATE by
    /// `specula_core::deflate`, and the trailer.
    pub(crate) fn make(data: &[u8], name: Option<&str>, header_crc: bool) -> Vec<u8> {
        let mut flags = 0;
        if name.is_some() {
            flags |= FNAME;
        }
        if header_crc {
            flags |= FHCRC;
        }
        let mut b = vec![0x1f, 0x8b, 8, flags, 0, 0, 0, 0, 0, 255];
        if let Some(n) = name {
            b.extend_from_slice(n.as_bytes());
            b.push(0);
        }
        if header_crc {
            let c = (crc32(&b) & 0xffff) as u16;
            b.extend_from_slice(&c.to_le_bytes());
        }
        b.extend(deflate::compress(data, deflate::Level::Default));
        b.extend_from_slice(&crc32(data).to_le_bytes());
        b.extend_from_slice(&(data.len() as u32).to_le_bytes());
        b
    }

    #[test]
    fn a_member_made_here_comes_back() {
        let data = b"0 .032 -.113 .201\n1 .029 -.105 .202\n".repeat(40);
        assert_eq!(gunzip(&make(&data, None, false), MAX_OUT).unwrap(), data);
        assert_eq!(gunzip(&make(&data, Some("x.target"), true), MAX_OUT).unwrap(), data);
    }

    #[test]
    fn a_flipped_crc_and_other_damage_are_refused_by_name() {
        let data = b"12 0.5 -0.25 1\n".repeat(30);
        let good = make(&data, Some("t"), true);
        let n = good.len();
        let mut bad = good.clone();
        bad[n - 8] ^= 1;
        assert_eq!(gunzip(&bad, MAX_OUT).unwrap_err().code, "gzip_crc");
        let mut bad = good.clone();
        bad[n - 4] ^= 1;
        assert_eq!(gunzip(&bad, MAX_OUT).unwrap_err().code, "gzip_length");
        let mut bad = good.clone();
        bad[0] = 0;
        assert_eq!(gunzip(&bad, MAX_OUT).unwrap_err().code, "gzip_magic");
        let mut bad = good.clone();
        bad[2] = 7;
        assert_eq!(gunzip(&bad, MAX_OUT).unwrap_err().code, "gzip_method");
        let mut bad = good.clone();
        bad[3] |= 0x80;
        assert_eq!(gunzip(&bad, MAX_OUT).unwrap_err().code, "gzip_flags");
        let mut bad = good.clone();
        bad[4] ^= 1; // MTIME, under the header's CRC-16
        assert_eq!(gunzip(&bad, MAX_OUT).unwrap_err().code, "gzip_header_crc");
        assert_eq!(gunzip(&good[..12], MAX_OUT).unwrap_err().code, "gzip_truncated");
        assert_eq!(gunzip(&good, 8).unwrap_err().code, "gzip_inflate");
        // Two members: the second's trailer is not the first's.
        let two = [make(b"first\n", None, false), make(b"second\n", None, false)].concat();
        assert_eq!(gunzip(&two, MAX_OUT).unwrap_err().code, "gzip_crc");
    }
}
