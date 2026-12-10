//! TNEF (`winmail.dat`, `application/ms-tnef`): the container Outlook sends instead of the
//! message's attachments when it writes in its own rich text format. Read here for the files it
//! holds and, for a message with no other body, its text. [MS-OXTNEF].
//!
//! Every length comes from the sender: each one is checked against what is left of the data,
//! and the counts are capped, so a forged stream costs no more than its own size.

const SIGNATURE: u32 = 0x223E_9F78;

const LEVEL_MESSAGE: u8 = 1;
const LEVEL_ATTACHMENT: u8 = 2;

// Attribute identifiers (the low 16 bits; the high ones give a type this reader does not need).
const ATT_BODY: u16 = 0x800C;
const ATT_ATTACH_DATA: u16 = 0x800F;
const ATT_ATTACH_TITLE: u16 = 0x8010;
const ATT_MAPI_PROPS: u16 = 0x9003;
const ATT_ATTACH_REND_DATA: u16 = 0x9002;
const ATT_ATTACHMENT: u16 = 0x9005;

// MAPI properties.
const PR_BODY: u16 = 0x1000;
const PR_BODY_HTML: u16 = 0x1013;
const PR_DISPLAY_NAME: u16 = 0x3001;
const PR_ATTACH_DATA: u16 = 0x3701;
const PR_ATTACH_LONG_FILENAME: u16 = 0x3707;
const PR_ATTACH_MIME_TAG: u16 = 0x370E;

const PT_SHORT: u16 = 0x0002;
const PT_LONG: u16 = 0x0003;
const PT_FLOAT: u16 = 0x0004;
const PT_DOUBLE: u16 = 0x0005;
const PT_CURRENCY: u16 = 0x0006;
const PT_APPTIME: u16 = 0x0007;
const PT_ERROR: u16 = 0x000A;
const PT_BOOLEAN: u16 = 0x000B;
const PT_OBJECT: u16 = 0x000D;
const PT_I8: u16 = 0x0014;
const PT_STRING8: u16 = 0x001E;
const PT_UNICODE: u16 = 0x001F;
const PT_SYSTIME: u16 = 0x0040;
const PT_CLSID: u16 = 0x0048;
const PT_BINARY: u16 = 0x0102;
const MV_FLAG: u16 = 0x1000;

/// Files listed from one container, at most: a real message is far below.
const MAX_FILES: usize = 300;
/// Properties read from one property list, at most.
const MAX_PROPS: usize = 4096;
/// Values of one multi-valued property, at most.
const MAX_VALUES: usize = 4096;

#[derive(Debug, Default)]
pub struct Tnef {
    pub files: Vec<File>,
    pub text: Option<String>,
    pub html: Option<String>,
}

impl Tnef {
    /// Holds something to show in its place: a container of Outlook's formatting alone stays a
    /// plain attachment.
    pub fn useful(&self) -> bool {
        !self.files.is_empty() || self.text.is_some() || self.html.is_some()
    }
}

#[derive(Debug, Default)]
pub struct File {
    pub name: String,
    pub mime: Option<String>,
    pub data: Vec<u8>,
}

/// Whether these bytes are a TNEF stream (its signature, whatever the part's name or type).
pub fn is_tnef(data: &[u8]) -> bool {
    data.get(..4).is_some_and(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) == SIGNATURE)
}

/// `None`: not a TNEF stream. A stream cut short keeps what was read before the cut.
pub fn parse(data: &[u8]) -> Option<Tnef> {
    if !is_tnef(data) {
        return None;
    }
    let mut r = Reader { data, pos: 6 };
    let mut out = Tnef::default();
    // Attributes of one attachment arrive together, opened by its rendering data.
    let mut current: Option<Pending> = None;
    while let Some((level, id, value)) = attribute(&mut r) {
        match (level, id) {
            (LEVEL_ATTACHMENT, ATT_ATTACH_REND_DATA) => {
                finish(&mut out, current.take());
                if out.files.len() >= MAX_FILES {
                    break;
                }
                current = Some(Pending::default());
            }
            (LEVEL_ATTACHMENT, ATT_ATTACH_TITLE) => {
                if let Some(p) = current.as_mut() {
                    p.title = Some(string8(value));
                }
            }
            (LEVEL_ATTACHMENT, ATT_ATTACH_DATA) => {
                if let Some(p) = current.as_mut() {
                    p.data = Some(value.to_vec());
                }
            }
            (LEVEL_ATTACHMENT, ATT_ATTACHMENT) => {
                if let Some(p) = current.as_mut() {
                    for (prop, value) in props(value) {
                        match (prop, value) {
                            (PR_ATTACH_LONG_FILENAME, Value::Text(t)) => p.long_name = Some(t),
                            (PR_DISPLAY_NAME, Value::Text(t)) => p.display_name = Some(t),
                            (PR_ATTACH_MIME_TAG, Value::Text(t)) => p.mime = Some(t),
                            (PR_ATTACH_DATA, Value::Bytes(b)) if p.data.is_none() => p.data = Some(b),
                            _ => {}
                        }
                    }
                }
            }
            (LEVEL_MESSAGE, ATT_BODY) => {
                let text = string8(value);
                if !text.trim().is_empty() {
                    out.text = Some(text);
                }
            }
            (LEVEL_MESSAGE, ATT_MAPI_PROPS) => {
                for (prop, value) in props(value) {
                    match (prop, value) {
                        (PR_BODY, Value::Text(t)) if out.text.is_none() && !t.trim().is_empty() => out.text = Some(t),
                        (PR_BODY_HTML, Value::Text(t)) if !t.trim().is_empty() => out.html = Some(t),
                        (PR_BODY_HTML, Value::Bytes(b)) => {
                            let t = String::from_utf8_lossy(&b).into_owned();
                            if !t.trim().is_empty() {
                                out.html = Some(t);
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    finish(&mut out, current);
    Some(out)
}

#[derive(Default)]
struct Pending {
    title: Option<String>,
    long_name: Option<String>,
    display_name: Option<String>,
    mime: Option<String>,
    data: Option<Vec<u8>>,
}

/// An attachment without data (a link, an embedded message this reader does not open) is left out.
fn finish(out: &mut Tnef, pending: Option<Pending>) {
    let Some(p) = pending else { return };
    let Some(data) = p.data else { return };
    let name = [p.long_name, p.display_name, p.title]
        .into_iter()
        .flatten()
        .map(|n| n.trim_end_matches('\0').trim().to_string())
        .find(|n| !n.is_empty())
        .unwrap_or_else(|| "sans-nom".into());
    let mime = p.mime.map(|m| m.trim_end_matches('\0').trim().to_ascii_lowercase()).filter(|m| !m.is_empty());
    out.files.push(File { name, mime, data });
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let s = self.data.get(self.pos..end)?;
        self.pos = end;
        Some(s)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|s| s[0])
    }

    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|s| u16::from_le_bytes([s[0], s[1]]))
    }

    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    /// A length-prefixed value, padded to 4 bytes.
    fn counted(&mut self) -> Option<&'a [u8]> {
        let len = self.u32()? as usize;
        let value = self.take(len)?;
        self.take((4 - len % 4) % 4);
        Some(value)
    }

    fn left(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }
}

/// (level, attribute id, value); the checksum is not checked: a wrong one spoils nothing here.
fn attribute<'a>(r: &mut Reader<'a>) -> Option<(u8, u16, &'a [u8])> {
    let level = r.u8()?;
    let id = (r.u32()? & 0xFFFF) as u16;
    let len = r.u32()? as usize;
    let value = r.take(len)?;
    r.u16()?;
    Some((level, id, value))
}

enum Value {
    Text(String),
    Bytes(Vec<u8>),
    Other,
}

/// A MAPI property list: (property id, value). Stops at the first value that does not fit.
fn props(data: &[u8]) -> Vec<(u16, Value)> {
    let mut r = Reader { data, pos: 0 };
    let mut out = Vec::new();
    let Some(count) = r.u32() else { return out };
    for _ in 0..(count as usize).min(MAX_PROPS) {
        let Some(prop) = prop(&mut r) else { break };
        out.push(prop);
    }
    out
}

fn prop(r: &mut Reader) -> Option<(u16, Value)> {
    let kind = r.u16()?;
    let id = r.u16()?;
    // A named property: its name comes first, and is of no use here.
    if id >= 0x8000 {
        r.take(16)?;
        if r.u32()? == 0 {
            r.u32()?;
        } else {
            r.counted()?;
        }
    }
    let multi = kind & MV_FLAG != 0;
    let base = kind & !MV_FLAG;
    let fixed = match base {
        PT_SHORT | PT_LONG | PT_FLOAT | PT_ERROR | PT_BOOLEAN => Some(4),
        PT_DOUBLE | PT_CURRENCY | PT_APPTIME | PT_I8 | PT_SYSTIME => Some(8),
        PT_CLSID => Some(16),
        PT_STRING8 | PT_UNICODE | PT_BINARY | PT_OBJECT => None,
        _ => return None,
    };
    if let Some(size) = fixed {
        let count = if multi { r.u32()? as usize } else { 1 };
        if count > MAX_VALUES || count.checked_mul(size)? > r.left() {
            return None;
        }
        r.take(count * size)?;
        return Some((id, Value::Other));
    }
    // Variable-size values always carry their count, even a single one.
    let count = r.u32()? as usize;
    if count > MAX_VALUES || count.checked_mul(4)? > r.left() {
        return None;
    }
    let mut first = None;
    for _ in 0..count {
        let value = r.counted()?;
        if first.is_none() {
            first = Some(value);
        }
    }
    let Some(value) = first.filter(|_| !multi) else { return Some((id, Value::Other)) };
    Some((
        id,
        match base {
            PT_STRING8 => Value::Text(string8(value)),
            PT_UNICODE => Value::Text(utf16(value)),
            PT_BINARY => Value::Bytes(value.to_vec()),
            // An attached file's data: a 16-byte interface id, then the bytes.
            PT_OBJECT => Value::Bytes(value.get(16..).unwrap_or_default().to_vec()),
            _ => Value::Other,
        },
    ))
}

/// An 8-bit string: UTF-8 when it is, else Windows-1252 (Outlook's in western Europe).
fn string8(b: &[u8]) -> String {
    let b = b.split(|&c| c == 0).next().unwrap_or_default();
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(b).0.into_owned(),
    }
}

fn utf16(b: &[u8]) -> String {
    let units: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn attr(out: &mut Vec<u8>, level: u8, id: u32, value: &[u8]) {
        out.push(level);
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&(value.len() as u32).to_le_bytes());
        out.extend_from_slice(value);
        let sum = value.iter().fold(0u16, |s, &b| s.wrapping_add(b as u16));
        out.extend_from_slice(&sum.to_le_bytes());
    }

    fn counted(out: &mut Vec<u8>, value: &[u8]) {
        out.extend_from_slice(&(value.len() as u32).to_le_bytes());
        out.extend_from_slice(value);
        out.resize(out.len() + (4 - value.len() % 4) % 4, 0);
    }

    fn unicode(s: &str) -> Vec<u8> {
        s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
    }

    /// A stream as Outlook writes it: a body, then two attachments, the second named by its long
    /// file name (in UTF-16) and preceded by a property of another type that must be skipped.
    pub(crate) fn sample() -> Vec<u8> {
        let mut s = Vec::new();
        s.extend_from_slice(&SIGNATURE.to_le_bytes());
        s.extend_from_slice(&0x0001u16.to_le_bytes());
        attr(&mut s, LEVEL_MESSAGE, 0x0002_800C, b"Bonjour, voici les documents.\0");
        attr(&mut s, LEVEL_ATTACHMENT, 0x0006_9002, &[1, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0]);
        attr(&mut s, LEVEL_ATTACHMENT, 0x0001_8010, b"COMPTE~1.TXT\0");
        attr(&mut s, LEVEL_ATTACHMENT, 0x0006_800F, b"ordre du jour");
        attr(&mut s, LEVEL_ATTACHMENT, 0x0006_9002, &[1, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0]);
        attr(&mut s, LEVEL_ATTACHMENT, 0x0001_8010, b"RAPPOR~1.PDF\0");
        attr(&mut s, LEVEL_ATTACHMENT, 0x0006_800F, b"%PDF-1.4 rapport");
        let mut props = Vec::new();
        props.extend_from_slice(&3u32.to_le_bytes());
        props.extend_from_slice(&PT_LONG.to_le_bytes());
        props.extend_from_slice(&0x0E21u16.to_le_bytes());
        props.extend_from_slice(&7u32.to_le_bytes());
        props.extend_from_slice(&PT_UNICODE.to_le_bytes());
        props.extend_from_slice(&PR_ATTACH_LONG_FILENAME.to_le_bytes());
        props.extend_from_slice(&1u32.to_le_bytes());
        counted(&mut props, &unicode("Rapport réunion.pdf"));
        props.extend_from_slice(&PT_STRING8.to_le_bytes());
        props.extend_from_slice(&PR_ATTACH_MIME_TAG.to_le_bytes());
        props.extend_from_slice(&1u32.to_le_bytes());
        counted(&mut props, b"application/pdf\0");
        attr(&mut s, LEVEL_ATTACHMENT, 0x0006_9005, &props);
        s
    }

    #[test]
    fn reads_the_files_and_the_text() {
        let t = parse(&sample()).unwrap();
        assert_eq!(t.text.as_deref(), Some("Bonjour, voici les documents."));
        assert_eq!(t.files.len(), 2);
        assert_eq!(t.files[0].name, "COMPTE~1.TXT");
        assert_eq!(t.files[0].data, b"ordre du jour");
        assert_eq!(t.files[1].name, "Rapport réunion.pdf");
        assert_eq!(t.files[1].mime.as_deref(), Some("application/pdf"));
        assert_eq!(t.files[1].data, b"%PDF-1.4 rapport");
    }

    #[test]
    fn a_stream_cut_short_keeps_what_came_before() {
        let full = sample();
        let t = parse(&full[..full.len() - 30]).unwrap();
        assert_eq!(t.files.len(), 2);
        assert_eq!(t.files[1].name, "RAPPOR~1.PDF", "its properties were cut off");
        for cut in 0..full.len() {
            parse(&full[..cut]);
        }
    }

    #[test]
    fn forged_lengths_and_counts_cost_nothing() {
        let mut s = Vec::new();
        s.extend_from_slice(&SIGNATURE.to_le_bytes());
        s.extend_from_slice(&0u16.to_le_bytes());
        attr(&mut s, LEVEL_ATTACHMENT, 0x0006_9002, &[0; 14]);
        let mut props = Vec::new();
        props.extend_from_slice(&u32::MAX.to_le_bytes());
        props.extend_from_slice(&(PT_LONG | MV_FLAG).to_le_bytes());
        props.extend_from_slice(&0x1234u16.to_le_bytes());
        props.extend_from_slice(&u32::MAX.to_le_bytes());
        attr(&mut s, LEVEL_ATTACHMENT, 0x0006_9005, &props);
        s.push(LEVEL_ATTACHMENT);
        s.extend_from_slice(&0x0006_800Fu32.to_le_bytes());
        s.extend_from_slice(&u32::MAX.to_le_bytes());
        let t = parse(&s).unwrap();
        assert!(t.files.is_empty());
    }

    #[test]
    fn other_data_is_not_tnef() {
        assert!(parse(b"plain text, not a container").is_none());
        assert!(parse(&[0x78, 0x9F]).is_none());
    }
}
