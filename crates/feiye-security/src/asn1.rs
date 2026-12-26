//! A deliberately small reader and writer for ASN.1 tag-length-value data.
//!
//! Signatures and PKCS#12 files are walked with this rather than with typed decoders because
//! validation needs the exact original bytes, and because files in the wild use BER and
//! loosely encoded certificates that strict decoders reject wholesale.

use feiye_core::{Error, Result};
use x509_cert::der::{asn1::ObjectIdentifier, Decode, Encode};

pub const INTEGER: u8 = 0x02;
pub const OCTETS: u8 = 0x04;
pub const OID: u8 = 0x06;
pub const SEQUENCE: u8 = 0x30;
pub const SET: u8 = 0x31;
/// `[n]`, constructed.
pub const fn context(n: u8) -> u8 {
    0xA0 | n
}

fn bad() -> Error {
    Error::Signature("The signature data is damaged.".into())
}

#[derive(Debug, Clone, Copy)]
pub struct Tlv<'a> {
    pub tag: u8,
    /// Tag, length and value.
    pub raw: &'a [u8],
    pub body: &'a [u8],
}

impl<'a> Tlv<'a> {
    pub fn children(&self) -> Reader<'a> {
        Reader(self.body)
    }
    pub fn oid(&self) -> Result<ObjectIdentifier> {
        ObjectIdentifier::from_der(self.raw).map_err(|_| bad())
    }
    /// A small non-negative integer.
    pub fn small(&self) -> Result<u64> {
        if self.tag != INTEGER || self.body.is_empty() || self.body.len() > 8 || self.body[0] & 0x80 != 0 {
            return Err(bad());
        }
        Ok(self.body.iter().fold(0, |v, b| v << 8 | *b as u64))
    }
    /// An integer without the padding byte that keeps it positive.
    pub fn magnitude(&self) -> &'a [u8] {
        let zeros = self.body.iter().take_while(|b| **b == 0).count();
        &self.body[zeros..]
    }
}

/// Reads definite-length elements in order.
#[derive(Debug, Clone, Copy)]
pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn peek(&self) -> Option<u8> {
        self.0.first().copied()
    }
    pub fn any(&mut self) -> Result<Tlv<'a>> {
        let (tag, len, head) = header(self.0)?;
        let end = head.checked_add(len.ok_or_else(bad)?).filter(|e| *e <= self.0.len()).ok_or_else(bad)?;
        let t = Tlv { tag, raw: &self.0[..end], body: &self.0[head..end] };
        self.0 = &self.0[end..];
        Ok(t)
    }
    pub fn expect(&mut self, tag: u8) -> Result<Tlv<'a>> {
        if self.peek() != Some(tag) {
            return Err(bad());
        }
        self.any()
    }
    pub fn optional(&mut self, tag: u8) -> Result<Option<Tlv<'a>>> {
        if self.peek() == Some(tag) { self.any().map(Some) } else { Ok(None) }
    }
    pub fn all(mut self) -> Result<Vec<Tlv<'a>>> {
        let mut v = vec![];
        while !self.is_empty() {
            v.push(self.any()?);
        }
        Ok(v)
    }
}

/// Tag, length (`None` = indefinite) and header size.
fn header(b: &[u8]) -> Result<(u8, Option<usize>, usize)> {
    let (&tag, &first) = (b.first().ok_or_else(bad)?, b.get(1).ok_or_else(bad)?);
    if tag & 0x1F == 0x1F {
        return Err(bad());
    }
    Ok(match first {
        0x80 => (tag, None, 2),
        0..=0x7F => (tag, Some(first as usize), 2),
        _ => {
            let n = (first & 0x7F) as usize;
            let digits = b.get(2..2 + n).filter(|_| n <= 4).ok_or_else(bad)?;
            (tag, Some(digits.iter().fold(0, |v, d| v << 8 | *d as usize)), 2 + n)
        }
    })
}

/// Rewrites one BER element with definite, minimal lengths and joined strings.
/// Returns it with whatever follows. DER input comes back unchanged.
pub fn normalise(b: &[u8]) -> Result<(Vec<u8>, &[u8])> {
    fn go(b: &[u8], depth: u32) -> Result<(Vec<u8>, usize)> {
        if depth > 40 {
            return Err(bad());
        }
        let (tag, len, head) = header(b)?;
        if tag & 0x20 == 0 {
            let end = head.checked_add(len.ok_or_else(bad)?).ok_or_else(bad)?;
            return Ok((tlv(tag, &[b.get(head..end).ok_or_else(bad)?]), end));
        }
        let limit = match len {
            Some(l) => head.checked_add(l).filter(|e| *e <= b.len()).ok_or_else(bad)?,
            None => b.len(),
        };
        let (mut at, mut body) = (head, Vec::new());
        loop {
            if len.is_some() && at == limit {
                break;
            }
            if len.is_none() && b.get(at..at + 2) == Some(&[0, 0]) {
                at += 2;
                break;
            }
            let (part, used) = go(b.get(at..limit).ok_or_else(bad)?, depth + 1)?;
            at += used;
            if tag == OCTETS | 0x20 {
                body.extend_from_slice(Reader(&part).expect(OCTETS)?.body);
            } else {
                body.extend_from_slice(&part);
            }
        }
        Ok((tlv(if tag == OCTETS | 0x20 { OCTETS } else { tag }, &[&body]), at))
    }
    let (out, used) = go(b, 0)?;
    Ok((out, &b[used..]))
}

/// Encodes one element from the concatenated `parts`.
pub fn tlv(tag: u8, parts: &[&[u8]]) -> Vec<u8> {
    let len: usize = parts.iter().map(|p| p.len()).sum();
    let mut out = Vec::with_capacity(len + 6);
    out.push(tag);
    if len < 0x80 {
        out.push(len as u8);
    } else {
        let bytes = (len as u64).to_be_bytes();
        let skip = bytes.iter().take_while(|b| **b == 0).count();
        out.push(0x80 | (8 - skip) as u8);
        out.extend_from_slice(&bytes[skip..]);
    }
    for p in parts {
        out.extend_from_slice(p);
    }
    out
}
pub fn oid(o: &ObjectIdentifier) -> Vec<u8> {
    tlv(OID, &[o.as_bytes()])
}
pub fn integer(v: u32) -> Vec<u8> {
    let b = v.to_be_bytes();
    unsigned(&b)
}
/// A non-negative INTEGER from big-endian bytes.
pub fn unsigned(b: &[u8]) -> Vec<u8> {
    let b = &b[b.iter().take_while(|x| **x == 0).count().min(b.len().saturating_sub(1))..];
    if b.first().is_none_or(|x| x & 0x80 != 0) { tlv(INTEGER, &[&[0], b]) } else { tlv(INTEGER, &[b]) }
}
/// SET OF, sorted as DER requires.
pub fn set(tag: u8, mut items: Vec<Vec<u8>>) -> Vec<u8> {
    items.sort();
    tlv(tag, &items.iter().map(Vec::as_slice).collect::<Vec<_>>())
}
pub fn encode(v: &impl Encode) -> Result<Vec<u8>> {
    v.to_der().map_err(|e| Error::Signature(e.to_string()))
}

/// ECDSA signature from the two numbers written side by side.
#[cfg(any(windows, test))]
pub fn ecdsa_der(raw: &[u8]) -> Vec<u8> {
    let (r, s) = raw.split_at(raw.len() / 2);
    tlv(SEQUENCE, &[&unsigned(r), &unsigned(s)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ber_becomes_der_and_der_is_untouched() {
        // Indefinite SEQUENCE holding a constructed OCTET STRING, then padding.
        let ber = [0x30, 0x80, 0x24, 0x80, 0x04, 0x01, 0xAA, 0x04, 0x81, 0x01, 0xBB, 0, 0, 0, 0, 9, 9];
        let (der, rest) = normalise(&ber).unwrap();
        assert_eq!(der, [0x30, 0x04, 0x04, 0x02, 0xAA, 0xBB]);
        assert_eq!(rest, [9, 9]);
        assert_eq!(normalise(&der).unwrap().0, der);
    }

    #[test]
    fn hostile_lengths_are_errors() {
        for b in [&[0x30][..], &[0x30, 0x84, 0xFF, 0xFF, 0xFF, 0xFF], &[0x30, 0x80, 0x30], &[0x3F, 0x01, 0x00], &[4, 5, 1]] {
            assert!(normalise(b).is_err() && Reader(b).any().is_err(), "{b:?}");
        }
        let deep = [0x30, 0x80].repeat(100_000);
        assert!(normalise(&deep).is_err());
    }

    #[test]
    fn integers_stay_positive() {
        assert_eq!(unsigned(&[0, 0, 0x80]), [2, 2, 0, 0x80]);
        assert_eq!(integer(0), [2, 1, 0]);
        assert_eq!(Reader(&integer(65537)).any().unwrap().small().unwrap(), 65537);
    }

    #[test]
    fn raw_ecdsa_pairs_become_der() {
        assert_eq!(ecdsa_der(&[0, 1, 0x80, 0]), [0x30, 8, 2, 1, 1, 2, 3, 0, 0x80, 0]);
    }
}
