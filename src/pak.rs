//! Reads and writes Chromium resource packs (format 5).
use std::collections::BTreeMap;
use std::io::{self, Read, Write};

pub struct Pak {
    encoding: [u8; 4],
    pub items: BTreeMap<u16, Vec<u8>>,
    aliases: Vec<u8>,
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("resource pack: {what}"))
}
fn u16_at(b: &[u8], at: usize) -> io::Result<u16> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]])).ok_or_else(|| bad("cut short"))
}
fn u32_at(b: &[u8], at: usize) -> io::Result<u32> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).ok_or_else(|| bad("cut short"))
}

impl Pak {
    pub fn parse(b: &[u8]) -> io::Result<Pak> {
        if u32_at(b, 0)? != 5 {
            return Err(bad("unknown format"));
        }
        let (count, alias_count) = (u16_at(b, 8)? as usize, u16_at(b, 10)? as usize);
        let mut items = BTreeMap::new();
        for i in 0..count {
            let at = 12 + i * 6;
            let (from, to) = (u32_at(b, at + 2)? as usize, u32_at(b, at + 8)? as usize);
            items.insert(u16_at(b, at)?, b.get(from..to).ok_or_else(|| bad("bad offset"))?.to_vec());
        }
        let at = 12 + (count + 1) * 6;
        let aliases = b.get(at..at + alias_count * 4).ok_or_else(|| bad("cut short"))?.to_vec();
        Ok(Pak { encoding: [b[4], b[5], b[6], b[7]], items, aliases })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let head = 12 + (self.items.len() + 1) * 6 + self.aliases.len();
        let mut out = Vec::with_capacity(head + self.items.values().map(Vec::len).sum::<usize>());
        out.extend(5u32.to_le_bytes());
        out.extend(self.encoding);
        out.extend((self.items.len() as u16).to_le_bytes());
        out.extend(((self.aliases.len() / 4) as u16).to_le_bytes());
        let mut at = head;
        for (id, data) in &self.items {
            out.extend(id.to_le_bytes());
            out.extend((at as u32).to_le_bytes());
            at += data.len();
        }
        out.extend(0u16.to_le_bytes());
        out.extend((at as u32).to_le_bytes());
        out.extend(&self.aliases);
        self.items.values().for_each(|d| out.extend(d));
        out
    }
}

const GZIP: [u8; 2] = [0x1f, 0x8b];

/// Unpacks gzip items; returns others unchanged.
pub fn unpack(data: &[u8]) -> io::Result<Vec<u8>> {
    if !data.starts_with(&GZIP) {
        return Ok(data.to_vec());
    }
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(data).read_to_end(&mut out)?;
    Ok(out)
}

/// Packs `data` the same way `like` was packed.
pub fn repack(data: &[u8], like: &[u8]) -> io::Result<Vec<u8>> {
    if !like.starts_with(&GZIP) {
        return Ok(data.to_vec());
    }
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    gz.write_all(data)?;
    gz.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let items = [(3, b"abc".to_vec()), (9, vec![]), (700, vec![7; 90])].into();
        let p = Pak { encoding: [1, 0, 0, 0], items, aliases: vec![1, 0, 2, 0] };
        let q = Pak::parse(&p.to_bytes()).unwrap();
        assert_eq!(p.items, q.items);
        assert_eq!(p.to_bytes(), q.to_bytes());
    }

    #[test]
    fn rejects_rubbish() {
        assert!(Pak::parse(b"").is_err());
        assert!(Pak::parse(&[5, 0, 0, 0, 1, 0, 0, 0, 9, 0, 0, 0]).is_err());
    }
}
