//! Big-endian byte cursor over a classfile, with bounds-checked reads.

use crate::error::{ClassFileError, Result};

/// Bounds-checked big-endian reader over a byte slice.
pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Reader { buf, pos: 0 }
    }

    pub fn pos(&self) -> usize {
        self.pos
    }

    pub fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if self.remaining() < n {
            return Err(ClassFileError::UnexpectedEof {
                need: n,
                have: self.remaining(),
                pos: self.pos,
            });
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    pub fn u16(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    pub fn u32(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn u64(&mut self) -> Result<u64> {
        let b = self.take(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Ok(u64::from_be_bytes(a))
    }

    /// Reads a `u2`-prefixed byte array (used for bytecode, flags...).
    pub fn byte_array(&mut self) -> Result<Vec<u8>> {
        let n = self.u16()? as usize;
        Ok(self.take(n)?.to_vec())
    }

    /// Reads an `u2`-prefixed modified-UTF-8 string (constant pool Utf8 body).
    pub fn utf8_body(&mut self, cp_index: usize) -> Result<String> {
        let n = self.u16()? as usize;
        let bytes = self.take(n)?;
        decode_modified_utf8(bytes, cp_index)
    }

    pub fn skip(&mut self, n: usize) -> Result<()> {
        self.take(n)?;
        Ok(())
    }

    /// Copies out `n` raw bytes (used by the attribute reader in class.rs).
    pub fn body(&mut self, n: usize) -> Result<Vec<u8>> {
        Ok(self.take(n)?.to_vec())
    }
}

/// Decodes the JVM's "modified UTF-8" (JVMS 4.4.7) into a Rust `String`.
///
/// Differences from standard UTF-8:
/// - U+0000 is encoded as `C0 80` instead of `00`.
/// - Supplementary characters (U+10000..) are encoded as a surrogate pair,
///   each surrogate encoded as a 3-byte sequence (`ED A0/B0 ..`).
pub fn decode_modified_utf8(bytes: &[u8], cp_index: usize) -> Result<String> {
    let mut out: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i];
        if b0 & 0x80 == 0 {
            // 1-byte form: 0xxxxxxx (0x01..0x7F; 0x00 is technically illegal)
            out.push(b0 as u16);
            i += 1;
        } else if b0 & 0xE0 == 0xC0 {
            // 2-byte form: 110xxxxx 10xxxxxx (also used for C0 80 = NUL)
            if i + 1 >= bytes.len() {
                return Err(ClassFileError::BadUtf8 { index: cp_index });
            }
            let b1 = bytes[i + 1];
            if b1 & 0xC0 != 0x80 {
                return Err(ClassFileError::BadUtf8 { index: cp_index });
            }
            let ch = (((b0 & 0x1F) as u16) << 6) | (b1 & 0x3F) as u16;
            out.push(ch);
            i += 2;
        } else if b0 & 0xF0 == 0xE0 {
            // 3-byte form: 1110xxxx 10xxxxxx 10xxxxxx
            if i + 2 >= bytes.len() {
                return Err(ClassFileError::BadUtf8 { index: cp_index });
            }
            let b1 = bytes[i + 1];
            let b2 = bytes[i + 2];
            if b1 & 0xC0 != 0x80 || b2 & 0xC0 != 0x80 {
                return Err(ClassFileError::BadUtf8 { index: cp_index });
            }
            let ch = (((b0 & 0x0F) as u16) << 12) | (((b1 & 0x3F) as u16) << 6) | (b2 & 0x3F) as u16;
            out.push(ch);
            i += 3;
        } else {
            return Err(ClassFileError::BadUtf8 { index: cp_index });
        }
    }
    // Combine surrogate pairs into Rust scalar characters.
    let mut s = String::with_capacity(out.len());
    let mut j = 0;
    while j < out.len() {
        let u = out[j];
        if (0xD800..0xDC00).contains(&u) {
            // High surrogate: must be followed by a low surrogate.
            if j + 1 >= out.len() || !(0xDC00..0xE000).contains(&out[j + 1]) {
                // Lone surrogate: keep as replacement char (HotSpot stores
                // these internally; they cannot appear in a well-formed Rust
                // string. Differential tests never produce them in practice.)
                s.push('\u{FFFD}');
                j += 1;
                continue;
            }
            let lo = out[j + 1];
            let c = 0x10000 + (((u - 0xD800) as u32) << 10) + (lo - 0xDC00) as u32;
            s.push(char::from_u32(c).unwrap_or('\u{FFFD}'));
            j += 2;
        } else if (0xDC00..0xE000).contains(&u) {
            s.push('\u{FFFD}');
            j += 1;
        } else {
            match char::from_u32(u as u32) {
                Some(c) => s.push(c),
                None => {
                    if u == 0 {
                        s.push('\0');
                    } else {
                        s.push('\u{FFFD}');
                    }
                }
            }
            j += 1;
        }
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_basic_reads() {
        let mut r = Reader::new(&[0xCA, 0xFE, 0xBA, 0xBE, 0x00, 0x01, 0x80]);
        assert_eq!(r.u32().unwrap(), 0xCAFEBABE);
        assert_eq!(r.u16().unwrap(), 1);
        assert_eq!(r.u8().unwrap(), 0x80);
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn reader_eof() {
        let mut r = Reader::new(&[1, 2, 3]);
        r.u32().unwrap_err();
    }

    #[test]
    fn modified_utf8_plain_ascii() {
        assert_eq!(decode_modified_utf8(b"Hello", 1).unwrap(), "Hello");
    }

    #[test]
    fn modified_utf8_nul_is_c0_80() {
        // U+0000 encoded as C0 80, per JVMS 4.4.7.
        let bytes = [0xC0, 0x80];
        assert_eq!(decode_modified_utf8(&bytes, 1).unwrap(), "\0");
    }

    #[test]
    fn modified_utf8_two_byte_accent() {
        // é = U+00E9 -> C3 A9
        let bytes = [0xC3, 0xA9];
        assert_eq!(decode_modified_utf8(&bytes, 1).unwrap(), "é");
    }

    #[test]
    fn modified_utf8_supplementary_surrogate_pair() {
        // U+1D400 MATHEMATICAL BOLD CAPITAL A = D800 DC00..D801 D400 range.
        // Encoded in classfiles as two 3-byte surrogate sequences:
        // high D800 -> ED A0 80, low DC00 -> ED B0 80 gives U+10000.
        let bytes = [0xED, 0xA0, 0x80, 0xED, 0xB0, 0x80];
        assert_eq!(decode_modified_utf8(&bytes, 1).unwrap(), "\u{10000}");
    }

    #[test]
    fn modified_utf8_rejects_continuation() {
        let bytes = [0xC3, 0x41];
        assert!(decode_modified_utf8(&bytes, 1).is_err());
    }
}
