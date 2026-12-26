//! CMS SignedData: the cryptographic message inside a signature's `/Contents`.

use crate::asn1::{self, context, integer, normalise, set, tlv, Reader, Tlv, INTEGER, OCTETS, SEQUENCE, SET};
use crate::identity::Signer;
use crate::keys::{self, Hash, KeyKind};
use feiye_core::{Error, Result};
use x509_cert::der::asn1::ObjectIdentifier as Oid;
use x509_cert::der::Decode;
use x509_cert::ext::pkix::SubjectKeyIdentifier;
use x509_cert::Certificate;

pub const DATA: Oid = Oid::new_unwrap("1.2.840.113549.1.7.1");
const SIGNED_DATA: Oid = Oid::new_unwrap("1.2.840.113549.1.7.2");
const CONTENT_TYPE: Oid = Oid::new_unwrap("1.2.840.113549.1.9.3");
const MESSAGE_DIGEST: Oid = Oid::new_unwrap("1.2.840.113549.1.9.4");
const SIGNING_TIME: Oid = Oid::new_unwrap("1.2.840.113549.1.9.5");
const SIGNING_CERT: Oid = Oid::new_unwrap("1.2.840.113549.1.9.16.2.12");
const SIGNING_CERT_V2: Oid = Oid::new_unwrap("1.2.840.113549.1.9.16.2.47");
const TIMESTAMP_TOKEN: Oid = Oid::new_unwrap("1.2.840.113549.1.9.16.2.14");

/// How the signature describes itself (`/SubFilter`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Format {
    /// `ETSI.CAdES.detached`, the PAdES baseline.
    #[default]
    Cades,
    /// `adbe.pkcs7.detached`, for readers that predate PAdES.
    Pkcs7,
}

/// Fetches an RFC 3161 token for a signature value.
pub type Stamp<'a> = &'a dyn Fn(&[u8]) -> Result<Vec<u8>>;

/// Signs a content digest (made with the key's own [`KeyKind::hash`]).
pub fn sign(signer: &dyn Signer, digest: &[u8], format: Format, stamp: Option<Stamp>) -> Result<Vec<u8>> {
    let cert = signer.certificate();
    let kind = KeyKind::of(cert)
        .ok_or_else(|| Error::Unsupported("Feiye can sign with RSA, P-256 and P-384 keys only.".into()))?;
    let hash = kind.hash();
    let der = asn1::encode(cert)?;

    let attribute = |o: &Oid, v: &[u8]| tlv(SEQUENCE, &[&asn1::oid(o), &tlv(SET, &[v])]);
    // ESSCertIDv2; SHA-256 is its default algorithm and therefore left out.
    let cert_id = tlv(SEQUENCE, &[&tlv(SEQUENCE, &[&tlv(SEQUENCE, &[&tlv(OCTETS, &[&Hash::Sha256.digest(&[&der])])])])]);
    let mut attributes = vec![
        attribute(&CONTENT_TYPE, &asn1::oid(&DATA)),
        attribute(&MESSAGE_DIGEST, &tlv(OCTETS, &[digest])),
        attribute(&SIGNING_CERT_V2, &cert_id),
    ];
    if format == Format::Pkcs7 {
        // PAdES forbids this attribute; the claimed time is in the PDF dictionary instead.
        let now = chrono::Utc::now().format("%y%m%d%H%M%SZ").to_string();
        attributes.push(attribute(&SIGNING_TIME, &tlv(0x17, &[now.as_bytes()])));
    }
    let to_sign = set(SET, attributes.clone());
    let signature = signer.sign_digest(&hash.digest(&[&to_sign]))?;
    if !keys::verify(cert, if kind == KeyKind::Rsa { keys::Padding::Pkcs1 } else { keys::Padding::Ecdsa }, hash, &hash.digest(&[&to_sign]), &signature)? {
        return Err(Error::Signature("The key does not belong to this certificate.".into()));
    }
    let unsigned = match stamp {
        Some(fetch) => set(context(1), vec![attribute(&TIMESTAMP_TOKEN, &fetch(&signature)?)]),
        None => vec![],
    };

    let t = cert.tbs_certificate();
    let sid = tlv(SEQUENCE, &[&asn1::encode(t.issuer())?, &tlv(INTEGER, &[t.serial_number().as_bytes()])]);
    let info = tlv(
        SEQUENCE,
        &[
            &integer(1),
            &sid,
            &hash.identifier(),
            &set(context(0), attributes),
            &kind.identifier(),
            &tlv(OCTETS, &[&signature]),
            &unsigned,
        ],
    );
    let mut certificates = vec![der];
    for c in signer.chain() {
        certificates.push(asn1::encode(c)?);
    }
    let signed = tlv(
        SEQUENCE,
        &[
            &integer(1),
            &tlv(SET, &[&hash.identifier()]),
            &tlv(SEQUENCE, &[&asn1::oid(&DATA)]),
            &set(context(0), certificates),
            &tlv(SET, &[&info]),
        ],
    );
    Ok(tlv(SEQUENCE, &[&asn1::oid(&SIGNED_DATA), &tlv(context(0), &[&signed])]))
}

/// Why a signature could not be confirmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// It is wrong, damaged or does not match.
    Broken(&'static str),
    /// It may be fine, but uses something we cannot check.
    Unsupported(&'static str),
}

/// A parsed SignedData with exactly one signer.
pub struct Message {
    pub content_type: Oid,
    pub content: Option<Vec<u8>>,
    pub certificates: Vec<Certificate>,
    pub hash: Hash,
    /// RFC 3161 token over [`Message::signature`].
    pub timestamp: Option<Vec<u8>>,
    pub signature: Vec<u8>,
    /// Signed attributes re-tagged as the SET that was actually signed.
    attributes: Option<Vec<u8>>,
    signer_id: Vec<u8>,
    algorithm: Vec<u8>,
}

pub struct Verified {
    /// Index into [`Message::certificates`].
    pub signer: usize,
    pub hash: Hash,
}

impl Message {
    /// Zero padding after the message is normal in PDF. Anything else is not.
    pub fn parse(bytes: &[u8]) -> std::result::Result<Message, Problem> {
        let damaged = Problem::Broken("The signature data is damaged.");
        let (der, rest) = normalise(bytes).map_err(|_| damaged.clone())?;
        if rest.iter().any(|b| *b != 0) {
            return Err(Problem::Broken("Unexpected data follows the signature."));
        }
        Self::walk(&der).map_err(|_| damaged)?
    }

    fn walk(der: &[u8]) -> Result<std::result::Result<Message, Problem>> {
        let mut info = Reader(der).expect(SEQUENCE)?.children();
        if info.any()?.oid()? != SIGNED_DATA {
            return Ok(Err(Problem::Broken("The signature data is of the wrong kind.")));
        }
        let mut sd = info.expect(context(0))?.children().expect(SEQUENCE)?.children();
        sd.expect(INTEGER)?;
        sd.expect(SET)?;
        let mut encap = sd.expect(SEQUENCE)?.children();
        let content_type = encap.any()?.oid()?;
        let content = match encap.optional(context(0))? {
            Some(c) => Some(c.children().any()?.body.to_vec()),
            None => None,
        };
        let certificates = match sd.optional(context(0))? {
            // Certificates we cannot read are skipped; the signer's own is required below.
            Some(c) => c.children().all()?.iter().filter_map(|c| Certificate::from_der(c.raw).ok()).collect(),
            None => vec![],
        };
        sd.optional(context(1))?;
        let signers = sd.expect(SET)?.children().all()?;
        let [signer] = signers[..] else {
            return Ok(Err(Problem::Broken("The signature must have exactly one signer.")));
        };
        let mut s = signer.children();
        s.expect(INTEGER)?;
        let signer_id = s.any()?.raw.to_vec();
        let Some(hash) = Hash::from_oid(&s.expect(SEQUENCE)?.children().any()?.oid()?) else {
            return Ok(Err(Problem::Unsupported("The signature uses a checksum that Feiye cannot verify.")));
        };
        let attributes = s.optional(context(0))?.map(|a| tlv(SET, &[a.body]));
        let algorithm = s.expect(SEQUENCE)?.raw.to_vec();
        let signature = s.expect(OCTETS)?.body.to_vec();
        let timestamp = match s.optional(context(1))? {
            Some(u) => attribute(&u, &TIMESTAMP_TOKEN)?.map(|t| t.raw.to_vec()),
            None => None,
        };
        Ok(Ok(Message {
            content_type,
            content,
            certificates,
            hash,
            timestamp,
            signature,
            attributes,
            signer_id,
            algorithm,
        }))
    }

    fn signer(&self) -> Option<usize> {
        let id = Reader(&self.signer_id).any().ok()?;
        self.certificates.iter().position(|c| {
            let t = c.tbs_certificate();
            if id.tag == SEQUENCE {
                let Ok(parts) = id.children().all() else { return false };
                let [issuer, serial] = parts[..] else { return false };
                let ours = Tlv { tag: INTEGER, raw: &[], body: t.serial_number().as_bytes() };
                x509_cert::name::Name::from_der(issuer.raw).is_ok_and(|n| n == *t.issuer()) && ours.magnitude() == serial.magnitude()
            } else {
                matches!(t.get_extension::<SubjectKeyIdentifier>(), Ok(Some((_, k))) if k.0.as_bytes() == id.body)
            }
        })
    }

    /// Checks the signature over content whose digest `digest` can compute.
    pub fn verify(&self, digest: impl Fn(Hash) -> Vec<u8>) -> std::result::Result<Verified, Problem> {
        let signer = self.signer().ok_or(Problem::Broken("The signature does not include the signer's certificate."))?;
        let cert = &self.certificates[signer];
        let content = digest(self.hash);
        let alg = Reader(&self.algorithm).any().ok();
        let Some((padding, named)) = alg.and_then(|a| keys::scheme(&a)) else {
            return Err(Problem::Unsupported("The signature uses an algorithm that Feiye cannot check."));
        };
        let signed = match &self.attributes {
            Some(a) => {
                self.check_attributes(a, cert, &content)?;
                named.unwrap_or(self.hash).digest(&[a])
            }
            None if self.content_type == DATA && named.is_none_or(|n| n == self.hash) => content,
            None => return Err(Problem::Broken("The signature lacks required details.")),
        };
        match keys::verify(cert, padding, named.unwrap_or(self.hash), &signed, &self.signature) {
            Ok(true) => Ok(Verified { signer, hash: weaker(self.hash, named) }),
            Ok(false) => Err(Problem::Broken("The signature does not match the signer's certificate.")),
            Err(_) => Err(Problem::Unsupported("The signature uses an algorithm that Feiye cannot check.")),
        }
    }

    fn check_attributes(&self, set: &[u8], cert: &Certificate, content: &[u8]) -> std::result::Result<(), Problem> {
        let damaged = |_| Problem::Broken("The signature data is damaged.");
        let set = Reader(set).any().map_err(damaged)?;
        let get = |o: &Oid| attribute(&set, o).map_err(damaged);
        if get(&CONTENT_TYPE)?.and_then(|t| t.oid().ok()) != Some(self.content_type) {
            return Err(Problem::Broken("The signature lacks required details."));
        }
        if get(&MESSAGE_DIGEST)?.filter(|t| t.tag == OCTETS).map(|t| t.body) != Some(content) {
            return Err(Problem::Broken("The document was changed after it was signed."));
        }
        // The signature may pin the certificate, so another one with the same key cannot be swapped in.
        for (o, default) in [(SIGNING_CERT_V2, Hash::Sha256), (SIGNING_CERT, Hash::Sha1)] {
            let Some(v) = get(&o)? else { continue };
            let pinned = || -> Result<bool> {
                let mut id = v.children().expect(SEQUENCE)?.children().expect(SEQUENCE)?.children();
                let hash = match id.optional(SEQUENCE)? {
                    Some(a) => Hash::from_oid(&a.children().any()?.oid()?),
                    None => Some(default),
                };
                let der = asn1::encode(cert)?;
                Ok(hash.is_some_and(|h| h.digest(&[&der]) == id.expect(OCTETS).map_or(&[][..], |t| t.body)))
            };
            if !pinned().map_err(damaged)? {
                return Err(Problem::Broken("The signature names a different certificate than the one enclosed."));
            }
        }
        Ok(())
    }
}

/// The hash that limits the strength of the signature.
fn weaker(a: Hash, b: Option<Hash>) -> Hash {
    if a == Hash::Sha1 || b == Some(Hash::Sha1) { Hash::Sha1 } else { a }
}

/// The single value of a single-valued attribute. Duplicates are an error.
fn attribute<'a>(set: &Tlv<'a>, oid: &Oid) -> Result<Option<Tlv<'a>>> {
    let mut found = None;
    for a in set.children().all()? {
        let mut a = a.children();
        if a.any()?.oid()? == *oid {
            let values = a.expect(SET)?.children().all()?;
            let ([v], None) = (&values[..], found) else {
                return Err(Error::Signature("duplicate attribute".into()));
            };
            found = Some(*v);
        }
    }
    Ok(found)
}
