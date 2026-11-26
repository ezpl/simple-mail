//! Minimal TNEF (winmail.dat, application/ms-tnef) reader following
//! [MS-OXTNEF]: returns each attached file's name and bytes, nothing else.
//! Input is untrusted, so every length is checked against the remaining data.

const SIGNATURE: u32 = 0x223E_9F78;
const LEVEL_ATTACHMENT: u8 = 2;
const ATT_ATTACH_REND_DATA: u32 = 0x0006_9002;
const ATT_ATTACH_TITLE: u32 = 0x0001_8010;
const ATT_ATTACH_DATA: u32 = 0x0006_800F;
const ATT_ATTACHMENT: u32 = 0x0006_9005;
const PR_ATTACH_LONG_FILENAME: u16 = 0x3707;
const MAX_ATTACHMENTS: usize = 500;

pub const MIME_TYPE: &str = "application/ms-tnef";

#[derive(Debug, PartialEq)]
pub struct TnefFile {
    pub filename: String,
    pub data: Vec<u8>,
}

#[derive(Debug, PartialEq)]
pub struct TnefError;

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], TnefError> {
        let end = self.pos.checked_add(n).ok_or(TnefError)?;
        let s = self.buf.get(self.pos..end).ok_or(TnefError)?;
        self.pos = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, TnefError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, TnefError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Result<u32, TnefError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn done(&self) -> bool {
        self.pos >= self.buf.len()
    }
}

/// Decode a winmail.dat body into its attached files. Attachments without
/// data (embedded messages, OLE objects) are skipped.
pub fn decode(input: &[u8]) -> Result<Vec<TnefFile>, TnefError> {
    let mut r = Reader { buf: input, pos: 0 };
    if r.u32()? != SIGNATURE {
        return Err(TnefError);
    }
    r.u16()?; // legacy key
    let mut files: Vec<(String, Option<String>, Option<Vec<u8>>)> = Vec::new();
    while !r.done() {
        let level = r.u8()?;
        let id = r.u32()?;
        let len = r.u32()? as usize;
        let data = r.take(len)?;
        r.u16()?; // checksum
        if level != LEVEL_ATTACHMENT {
            continue;
        }
        if id == ATT_ATTACH_REND_DATA {
            if files.len() >= MAX_ATTACHMENTS {
                return Err(TnefError);
            }
            files.push((String::new(), None, None));
            continue;
        }
        let Some(current) = files.last_mut() else { continue };
        match id {
            ATT_ATTACH_TITLE => current.0 = decode_8bit(data),
            ATT_ATTACH_DATA => current.2 = Some(data.to_vec()),
            // A malformed property block only costs the long name.
            ATT_ATTACHMENT => current.1 = long_filename(data).ok().flatten(),
            _ => {}
        }
    }
    Ok(files
        .into_iter()
        .filter_map(|(title, long, data)| {
            let filename = long.filter(|n| !n.trim().is_empty())
                .or(Some(title).filter(|n| !n.trim().is_empty()))
                .unwrap_or_else(|| "attachment".to_string());
            data.map(|data| TnefFile { filename, data })
        })
        .collect())
}

/// Find PR_ATTACH_LONG_FILENAME in an attAttachment MAPI property block.
fn long_filename(block: &[u8]) -> Result<Option<String>, TnefError> {
    let mut r = Reader { buf: block, pos: 0 };
    let count = r.u32()?;
    let mut found = None;
    for _ in 0..count {
        let ptype = r.u16()?;
        let pid = r.u16()?;
        if pid >= 0x8000 {
            r.take(16)?; // property set GUID
            if r.u32()? == 0 {
                r.u32()?;
            } else {
                let n = r.u32()? as usize;
                r.take(pad4(n)?)?;
            }
        }
        let multi = ptype & 0x1000 != 0;
        let base = ptype & !0x1000;
        let values = if multi || matches!(base, 0x001E | 0x001F | 0x0102 | 0x000D) { r.u32()? } else { 1 };
        for _ in 0..values {
            let value = match base {
                0x0001 | 0x0002 | 0x0003 | 0x0004 | 0x000A | 0x000B => r.take(4)?,
                0x0005 | 0x0006 | 0x0007 | 0x0014 | 0x0040 => r.take(8)?,
                0x0048 => r.take(16)?,
                0x001E | 0x001F | 0x0102 | 0x000D => {
                    let n = r.u32()? as usize;
                    let v = r.take(n)?;
                    r.take(pad4(n)? - n)?;
                    v
                }
                _ => return Err(TnefError),
            };
            if pid == PR_ATTACH_LONG_FILENAME && found.is_none() {
                found = match base {
                    0x001E => Some(decode_8bit(value)),
                    0x001F => Some(decode_utf16(value)),
                    _ => None,
                };
            }
        }
    }
    Ok(found)
}

fn pad4(n: usize) -> Result<usize, TnefError> {
    n.checked_add(3).map(|v| v & !3).ok_or(TnefError)
}

fn trim_nul(s: String) -> String {
    s.trim_end_matches('\0').to_string()
}

/// 8-bit strings carry the sender's code page, which is not tracked here:
/// UTF-8 when valid, otherwise Latin-1.
fn decode_8bit(b: &[u8]) -> String {
    let s = match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| c as char).collect(),
    };
    trim_nul(s)
}

fn decode_utf16(b: &[u8]) -> String {
    let units: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    trim_nul(String::from_utf16_lossy(&units))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attr(out: &mut Vec<u8>, level: u8, id: u32, data: &[u8]) {
        out.push(level);
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
        let sum = data.iter().fold(0u16, |a, &b| a.wrapping_add(b as u16));
        out.extend_from_slice(&sum.to_le_bytes());
    }

    fn sample() -> Vec<u8> {
        let mut t = Vec::new();
        t.extend_from_slice(&SIGNATURE.to_le_bytes());
        t.extend_from_slice(&0x1234u16.to_le_bytes());
        attr(&mut t, 1, 0x0008_9006, b"\x01\0\0\0"); // attTnefVersion, message level
        attr(&mut t, 2, ATT_ATTACH_REND_DATA, &[0u8; 14]);
        attr(&mut t, 2, ATT_ATTACH_TITLE, b"QUARTE~1.TXT\0");
        attr(&mut t, 2, ATT_ATTACH_DATA, b"hello winmail");
        // Property block: one fixed property, then the UTF-16 long filename.
        let name: Vec<u8> = "Quarterly report å.txt\0".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let mut props = Vec::new();
        props.extend_from_slice(&2u32.to_le_bytes());
        props.extend_from_slice(&0x0003u16.to_le_bytes());
        props.extend_from_slice(&0x0E21u16.to_le_bytes());
        props.extend_from_slice(&7u32.to_le_bytes());
        props.extend_from_slice(&0x001Fu16.to_le_bytes());
        props.extend_from_slice(&PR_ATTACH_LONG_FILENAME.to_le_bytes());
        props.extend_from_slice(&1u32.to_le_bytes());
        props.extend_from_slice(&(name.len() as u32).to_le_bytes());
        props.extend_from_slice(&name);
        props.resize(props.len() + (4 - name.len() % 4) % 4, 0);
        attr(&mut t, 2, ATT_ATTACHMENT, &props);
        t
    }

    #[test]
    fn decodes_long_name_and_bytes() {
        let files = decode(&sample()).unwrap();
        assert_eq!(files, vec![TnefFile { filename: "Quarterly report å.txt".into(), data: b"hello winmail".to_vec() }]);
    }

    #[test]
    fn malformed_input_is_an_error() {
        let full = sample();
        // No truncation may panic; one inside the last attribute must error.
        for cut in 0..full.len() {
            let _ = decode(&full[..cut]);
        }
        assert_eq!(decode(&full[..full.len() - 1]), Err(TnefError));
        let mut bad_len = full.clone();
        bad_len[11..15].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(decode(&bad_len), Err(TnefError));
        assert_eq!(decode(b"not tnef at all"), Err(TnefError));
    }
}
