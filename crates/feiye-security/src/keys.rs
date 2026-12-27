//! Hashes and public-key algorithms used by signatures and certificates.

use crate::asn1::{self, Tlv};
use rsa::pkcs1v15;
use rsa::signature::hazmat::PrehashVerifier;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha384, Sha512};
use feiye_core::{Error, Result};
use x509_cert::der::asn1::ObjectIdentifier as Oid;
use x509_cert::der::{Decode, Encode};
use x509_cert::spki::SubjectPublicKeyInfoRef;
use x509_cert::Certificate;

const RSA: Oid = Oid::new_unwrap("1.2.840.113549.1.1.1");
const RSA_PSS: Oid = Oid::new_unwrap("1.2.840.113549.1.1.10");
const EC_KEY: Oid = Oid::new_unwrap("1.2.840.10045.2.1");
const P256: Oid = Oid::new_unwrap("1.2.840.10045.3.1.7");
const P384: Oid = Oid::new_unwrap("1.3.132.0.34");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hash {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

impl Hash {
    pub fn from_oid(o: &Oid) -> Option<Hash> {
        Some(match o.to_string().as_str() {
            "1.3.14.3.2.26" => Hash::Sha1,
            "2.16.840.1.101.3.4.2.1" => Hash::Sha256,
            "2.16.840.1.101.3.4.2.2" => Hash::Sha384,
            "2.16.840.1.101.3.4.2.3" => Hash::Sha512,
            _ => return None,
        })
    }
    pub fn oid(self) -> Oid {
        Oid::new_unwrap(match self {
            Hash::Sha1 => "1.3.14.3.2.26",
            Hash::Sha256 => "2.16.840.1.101.3.4.2.1",
            Hash::Sha384 => "2.16.840.1.101.3.4.2.2",
            Hash::Sha512 => "2.16.840.1.101.3.4.2.3",
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Hash::Sha1 => "SHA-1",
            Hash::Sha256 => "SHA-256",
            Hash::Sha384 => "SHA-384",
            Hash::Sha512 => "SHA-512",
        }
    }
    pub fn digest(self, parts: &[&[u8]]) -> Vec<u8> {
        fn go<D: Digest>(parts: &[&[u8]]) -> Vec<u8> {
            let mut d = D::new();
            for p in parts {
                d.update(p);
            }
            d.finalize().to_vec()
        }
        match self {
            Hash::Sha1 => go::<Sha1>(parts),
            Hash::Sha256 => go::<Sha256>(parts),
            Hash::Sha384 => go::<Sha384>(parts),
            Hash::Sha512 => go::<Sha512>(parts),
        }
    }
    /// `AlgorithmIdentifier` as DER.
    pub fn identifier(self) -> Vec<u8> {
        asn1::tlv(asn1::SEQUENCE, &[&asn1::oid(&self.oid())])
    }
}

/// What kind of key a certificate holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    Rsa,
    P256,
    P384,
}

impl KeyKind {
    pub fn of(cert: &Certificate) -> Option<KeyKind> {
        let alg = &cert.tbs_certificate().subject_public_key_info().algorithm;
        if alg.oid == RSA || alg.oid == RSA_PSS {
            return Some(KeyKind::Rsa);
        }
        let curve = alg.parameters.as_ref()?.decode_as::<Oid>().ok()?;
        match (alg.oid, curve) {
            (EC_KEY, P256) => Some(KeyKind::P256),
            (EC_KEY, P384) => Some(KeyKind::P384),
            _ => None,
        }
    }
    /// How signatures made with this key are packed.
    pub fn padding(self) -> Padding {
        if self == KeyKind::Rsa { Padding::Pkcs1 } else { Padding::Ecdsa }
    }
    /// The hash to pair with this key when signing.
    pub fn hash(self) -> Hash {
        if self == KeyKind::P384 { Hash::Sha384 } else { Hash::Sha256 }
    }
    /// `signatureAlgorithm` for a signature made with this key and [`KeyKind::hash`].
    pub fn identifier(self) -> Vec<u8> {
        let (oid, null) = match self {
            KeyKind::Rsa => ("1.2.840.113549.1.1.1", true),
            KeyKind::P256 => ("1.2.840.10045.4.3.2", false),
            KeyKind::P384 => ("1.2.840.10045.4.3.3", false),
        };
        let params: &[u8] = if null { &[5, 0] } else { &[] };
        asn1::tlv(asn1::SEQUENCE, &[&asn1::oid(&Oid::new_unwrap(oid)), params])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Padding {
    Pkcs1,
    Pss,
    Ecdsa,
}

/// Reads a signature `AlgorithmIdentifier`. The hash is `None` when it is implied by context.
pub fn scheme(alg: &Tlv) -> Option<(Padding, Option<Hash>)> {
    let mut r = alg.children();
    let oid = r.any().ok()?.oid().ok()?;
    let h = |p, h| Some((p, Some(h)));
    match oid.to_string().as_str() {
        "1.2.840.113549.1.1.1" => Some((Padding::Pkcs1, None)),
        "1.2.840.113549.1.1.5" => h(Padding::Pkcs1, Hash::Sha1),
        "1.2.840.113549.1.1.11" => h(Padding::Pkcs1, Hash::Sha256),
        "1.2.840.113549.1.1.12" => h(Padding::Pkcs1, Hash::Sha384),
        "1.2.840.113549.1.1.13" => h(Padding::Pkcs1, Hash::Sha512),
        "1.2.840.10045.2.1" => Some((Padding::Ecdsa, None)),
        "1.2.840.10045.4.1" => h(Padding::Ecdsa, Hash::Sha1),
        "1.2.840.10045.4.3.2" => h(Padding::Ecdsa, Hash::Sha256),
        "1.2.840.10045.4.3.3" => h(Padding::Ecdsa, Hash::Sha384),
        "1.2.840.10045.4.3.4" => h(Padding::Ecdsa, Hash::Sha512),
        "1.2.840.113549.1.1.10" => {
            // hashAlgorithm [0] DEFAULT sha1
            let params = r.optional(asn1::SEQUENCE).ok()?;
            let hash = match params.and_then(|p| p.children().optional(asn1::context(0)).ok().flatten()) {
                Some(t) => Hash::from_oid(&t.children().any().ok()?.children().any().ok()?.oid().ok()?)?,
                None => Hash::Sha1,
            };
            h(Padding::Pss, hash)
        }
        _ => None,
    }
}

/// Whether `signature` over `digest` was made with the key in `cert`.
/// `Err` means the algorithm is unknown, not that the signature is wrong.
pub fn verify(cert: &Certificate, padding: Padding, hash: Hash, digest: &[u8], signature: &[u8]) -> Result<bool> {
    let unsupported = || Error::Unsupported("This signature uses an algorithm that Feiye cannot check.".into());
    let der = cert.tbs_certificate().subject_public_key_info().to_der().map_err(|_| unsupported())?;
    let kind = KeyKind::of(cert).ok_or_else(unsupported)?;
    match (kind, padding) {
        (KeyKind::Rsa, Padding::Pkcs1 | Padding::Pss) => {
            let info = SubjectPublicKeyInfoRef::from_der(&der).map_err(|_| unsupported())?;
            let bits = info.subject_public_key.raw_bytes();
            let key = <rsa::PublicKey as rsa::pkcs1::DecodeRsaPublicKey>::from_pkcs1_der(bits).map_err(|_| unsupported())?;
            Ok(if padding == Padding::Pkcs1 {
                let Ok(sig) = pkcs1v15::Signature::try_from(signature) else { return Ok(false) };
                match hash {
                    Hash::Sha1 => pkcs1v15::VerifyingKey::<Sha1>::new(key).verify_prehash(digest, &sig),
                    Hash::Sha256 => pkcs1v15::VerifyingKey::<Sha256>::new(key).verify_prehash(digest, &sig),
                    Hash::Sha384 => pkcs1v15::VerifyingKey::<Sha384>::new(key).verify_prehash(digest, &sig),
                    Hash::Sha512 => pkcs1v15::VerifyingKey::<Sha512>::new(key).verify_prehash(digest, &sig),
                }
            } else {
                use rsa::pss::{Signature, VerifyingKey};
                let Ok(sig) = Signature::try_from(signature) else { return Ok(false) };
                match hash {
                    Hash::Sha1 => VerifyingKey::<Sha1>::new_with_auto_salt_len(key).verify_prehash(digest, &sig),
                    Hash::Sha256 => VerifyingKey::<Sha256>::new_with_auto_salt_len(key).verify_prehash(digest, &sig),
                    Hash::Sha384 => VerifyingKey::<Sha384>::new_with_auto_salt_len(key).verify_prehash(digest, &sig),
                    Hash::Sha512 => VerifyingKey::<Sha512>::new_with_auto_salt_len(key).verify_prehash(digest, &sig),
                }
            }
            .is_ok())
        }
        (KeyKind::P256, Padding::Ecdsa) => {
            use p256::pkcs8::DecodePublicKey;
            let key = p256::ecdsa::VerifyingKey::from_public_key_der(&der).map_err(|_| unsupported())?;
            let Ok(sig) = p256::ecdsa::Signature::from_der(signature) else { return Ok(false) };
            Ok(key.verify_prehash(digest, &sig).is_ok())
        }
        (KeyKind::P384, Padding::Ecdsa) => {
            use p384::pkcs8::DecodePublicKey;
            let key = p384::ecdsa::VerifyingKey::from_public_key_der(&der).map_err(|_| unsupported())?;
            let Ok(sig) = p384::ecdsa::Signature::from_der(signature) else { return Ok(false) };
            Ok(key.verify_prehash(digest, &sig).is_ok())
        }
        _ => Ok(false),
    }
}

/// Whether `issuer`'s key signed `cert`.
pub fn issued_by(cert: &Certificate, issuer: &Certificate) -> bool {
    let check = || -> Option<bool> {
        let alg = cert.signature_algorithm().to_der().ok()?;
        let (padding, hash) = scheme(&asn1::Reader(&alg).any().ok()?)?;
        let hash = hash?;
        let tbs = cert.tbs_certificate().to_der().ok()?;
        verify(issuer, padding, hash, &hash.digest(&[&tbs]), cert.signature().raw_bytes()).ok()
    };
    cert.tbs_certificate().issuer() == issuer.tbs_certificate().subject() && check().unwrap_or(false)
}
