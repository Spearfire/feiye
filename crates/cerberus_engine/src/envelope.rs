use crate::asn1::{self, context, integer, normalise, tlv, Reader, Tlv, INTEGER, OCTETS, SEQUENCE, SET};
use crate::cms::{self, DATA};
use crate::identity::Signer;
use crate::keys::{Hash, KeyKind};
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
use core_engine::{Error, Result};
use rsa::rand_core::UnwrapErr;
use x509_cert::der::asn1::ObjectIdentifier as Oid;
use x509_cert::der::Encode;
use x509_cert::spki::SubjectPublicKeyInfoRef;
use x509_cert::ext::pkix::KeyUsage;
use x509_cert::Certificate;
use zeroize::Zeroizing;

const ENVELOPED: Oid = Oid::new_unwrap("1.2.840.113549.1.7.3");
const RSA: Oid = Oid::new_unwrap("1.2.840.113549.1.1.1");
const RSA_OAEP: Oid = Oid::new_unwrap("1.2.840.113549.1.1.7");
const AES256: Oid = Oid::new_unwrap("2.16.840.1.101.3.4.1.42");

/// Whether something can be locked to this certificate: an RSA key that is not reserved for signing.
pub fn can_receive(cert: &Certificate) -> bool {
    KeyKind::of(cert) == Some(KeyKind::Rsa)
        && match cert.tbs_certificate().get_extension::<KeyUsage>() {
            Ok(Some((_, u))) => u.key_encipherment(),
            Ok(None) => true,
            Err(_) => false,
        }
}

/// Seals a few bytes so that only the holders of these certificates can read them.
pub fn seal(plain: &[u8], people: &[Certificate]) -> Result<Vec<u8>> {
    let key = Zeroizing::new(crate::random::<32>());
    let iv = crate::random::<16>();
    let body = cbc::Encryptor::<aes::Aes256>::new(&(*key).into(), &iv.into()).encrypt_padded_vec::<Pkcs7>(plain);
    let mut list = vec![];
    for c in people {
        if !can_receive(c) {
            return Err(Error::Unsupported("One of these certificates is for signing only, so nothing can be locked to it.".into()));
        }
        let fail = |_| Error::Unsupported("One of these certificates cannot be used for this.".into());
        let der = c.tbs_certificate().subject_public_key_info().to_der().map_err(|_| fail(rsa::Error::Decryption))?;
        let info = SubjectPublicKeyInfoRef::try_from(&der[..]).map_err(|_| fail(rsa::Error::Decryption))?;
        let public = <rsa::PublicKey as rsa::pkcs1::DecodeRsaPublicKey>::from_pkcs1_der(info.subject_public_key.raw_bytes())
            .map_err(|_| fail(rsa::Error::Decryption))?;
        let wrapped = public.encrypt(&mut UnwrapErr(getrandom::SysRng), rsa::Pkcs1v15Encrypt, &key[..]).map_err(fail)?;
        let algorithm = tlv(SEQUENCE, &[&asn1::oid(&RSA), &[5, 0]]);
        list.push(tlv(SEQUENCE, &[&integer(0), &cms::serial_of(c)?, &algorithm, &tlv(OCTETS, &[&wrapped])]));
    }
    let content = tlv(
        SEQUENCE,
        &[&asn1::oid(&DATA), &tlv(SEQUENCE, &[&asn1::oid(&AES256), &tlv(OCTETS, &[&iv])]), &tlv(0x80, &[&body])],
    );
    let data = tlv(SEQUENCE, &[&integer(0), &asn1::set(SET, list), &content]);
    Ok(tlv(SEQUENCE, &[&asn1::oid(&ENVELOPED), &tlv(context(0), &[&data])]))
}

/// One sealed message, and who can read it.
pub struct Envelope {
    recipients: Vec<Recipient>,
    cipher: String,
    /// The start value, and for RC2 the marker of its strength.
    iv: Vec<u8>,
    strength: Option<u64>,
    body: Vec<u8>,
}
struct Recipient {
    id: Vec<u8>,
    wrapping: Option<Wrapping>,
    wrapped: Vec<u8>,
}

/// How a key was encrypted to somebody.
#[derive(Debug, Clone, Copy)]
pub enum Wrapping {
    Pkcs1,
    Oaep(Hash),
}

fn wrapping(algorithm: &Tlv) -> Result<Option<Wrapping>> {
    let mut a = algorithm.children();
    let oid = a.any()?.oid()?;
    if oid == RSA {
        return Ok(Some(Wrapping::Pkcs1));
    }
    if oid != RSA_OAEP {
        return Ok(None);
    }
    let Some(p) = a.optional(SEQUENCE)? else { return Ok(Some(Wrapping::Oaep(Hash::Sha1))) };
    let mut p = p.children();
    let first = |t: Tlv| -> Result<Option<Hash>> { Ok(Hash::from_oid(&t.children().any()?.oid()?)) };
    let hash = match p.optional(context(0))? {
        Some(h) => first(h.children().any()?)?,
        None => Some(Hash::Sha1),
    };
    let mask = match p.optional(context(1))? {
        Some(m) => {
            let mut m = m.children().any()?.children();
            m.any()?;
            first(m.any()?)?
        }
        None => Some(Hash::Sha1),
    };
    Ok(hash.filter(|_| hash == mask && p.is_empty()).map(Wrapping::Oaep))
}

impl Envelope {
    pub fn parse(bytes: &[u8]) -> Result<Envelope> {
        let (der, _) = normalise(bytes)?;
        let damaged = || Error::Signature("The list of people this document is locked to is damaged.".into());
        let mut info = Reader(&der).expect(SEQUENCE)?.children();
        if info.any()?.oid()? != ENVELOPED {
            return Err(damaged());
        }
        let mut data = info.expect(context(0))?.children().expect(SEQUENCE)?.children();
        data.expect(INTEGER)?;
        data.optional(context(0))?;
        let mut recipients = vec![];
        for r in data.expect(SET)?.children().all()?.into_iter().filter(|r| r.tag == SEQUENCE) {
            let mut r = r.children();
            r.expect(INTEGER)?;
            let id = r.any()?.raw.to_vec();
            let wrapping = wrapping(&r.expect(SEQUENCE)?)?;
            recipients.push(Recipient { id, wrapping, wrapped: r.expect(OCTETS)?.body.to_vec() });
        }
        let mut content = data.expect(SEQUENCE)?.children();
        content.any()?.oid()?;
        let mut algorithm = content.expect(SEQUENCE)?.children();
        let cipher = algorithm.any()?.oid()?.to_string();
        let how = algorithm.any()?;
        let (iv, strength) = if how.tag == SEQUENCE {
            let mut p = how.children();
            let strength = p.optional(INTEGER)?.map(|v| v.magnitude().iter().fold(0, |n, b| n << 8 | *b as u64));
            (p.expect(OCTETS)?.body.to_vec(), strength)
        } else {
            (how.body.to_vec(), None)
        };
        let body = content.any()?;
        let body = if body.tag == context(0) { body.children().all()?.iter().flat_map(|p| p.body.to_vec()).collect() } else { body.body.to_vec() };
        Ok(Envelope { recipients, cipher, iv, strength, body })
    }

    pub fn len(&self) -> usize {
        self.recipients.len()
    }

    fn slot(&self, cert: &Certificate) -> Option<&Recipient> {
        self.recipients.iter().find(|r| Reader(&r.id).any().is_ok_and(|id: Tlv| cms::names(&id, cert)))
    }
    pub fn opens_for(&self, cert: &Certificate) -> bool {
        self.slot(cert).is_some()
    }

    pub fn open(&self, holder: &dyn Signer) -> Result<Zeroizing<Vec<u8>>> {
        let slot = self.slot(holder.certificate()).ok_or(Error::NotFound("This document is not locked to that certificate.".into()))?;
        let unknown = || Error::Unsupported("This document is locked in a way that Feiye does not support.".into());
        let key = holder.unwrap_key(&slot.wrapped, slot.wrapping.ok_or_else(unknown)?)?;
        fn go<C: BlockModeDecrypt + KeyIvInit>(key: &[u8], iv: &[u8], data: &[u8]) -> Option<Vec<u8>> {
            C::new_from_slices(key, iv).ok()?.decrypt_padded_vec::<Pkcs7>(data).ok()
        }
        let plain = match self.cipher.as_str() {
            "2.16.840.1.101.3.4.1.2" => go::<cbc::Decryptor<aes::Aes128>>(&key, &self.iv, &self.body),
            "2.16.840.1.101.3.4.1.22" => go::<cbc::Decryptor<aes::Aes192>>(&key, &self.iv, &self.body),
            "2.16.840.1.101.3.4.1.42" => go::<cbc::Decryptor<aes::Aes256>>(&key, &self.iv, &self.body),
            "1.2.840.113549.3.7" => go::<cbc::Decryptor<des::TdesEde3>>(&key, &self.iv, &self.body),
            "1.2.840.113549.3.2" => {
                let bits = match self.strength {
                    Some(160) => 40,
                    Some(120) => 64,
                    Some(58) => 128,
                    _ => return Err(unknown()),
                };
                crate::pkcs12::rc2_cbc(&key, bits, &self.iv, &self.body)
            }
            _ => return Err(unknown()),
        };
        plain.map(Zeroizing::new).ok_or_else(|| Error::Unsupported("The key of this certificate does not fit this document.".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::FileIdentity;

    fn rita() -> FileIdentity {
        FileIdentity::read(include_bytes!("../tests/data/rsa-modern.p12"), "t\u{eb}st1").unwrap()
    }

    #[test]
    fn messages_sealed_by_windows_open() {
        let plain: Vec<u8> = (1..=24).collect();
        for (cipher, bytes) in [
            ("3des", &include_bytes!("../tests/data/windows-3des.p7m")[..]),
            ("aes256", include_bytes!("../tests/data/windows-aes256.p7m")),
            ("rc2", include_bytes!("../tests/data/windows-rc2.p7m")),
        ] {
            let e = Envelope::parse(bytes).unwrap();
            assert!(e.len() == 1 && e.opens_for(rita().certificate()));
            assert_eq!(**e.open(&rita()).unwrap_or_else(|e| panic!("{cipher}: {e}")), plain, "{cipher}");
        }
        let cut = &include_bytes!("../tests/data/windows-3des.p7m")[..200];
        assert!(Envelope::parse(cut).is_err());
    }
}