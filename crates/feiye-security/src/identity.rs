//! Digital IDs: certificates with a private key we can sign with.

use crate::asn1::{self, tlv, SEQUENCE, SET};
use crate::keys::KeyKind;
use crate::pkcs12;
use rsa::rand_core::UnwrapErr;
use rsa::signature::hazmat::PrehashSigner;
use rsa::signature::SignatureEncoding;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use feiye_core::{Error, Result};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use x509_cert::builder::{profile::BuilderProfile, Builder, CertificateBuilder};
use x509_cert::der::asn1::ObjectIdentifier as Oid;
use x509_cert::der::{Decode, Encode};
use x509_cert::ext::pkix::{BasicConstraints, ExtendedKeyUsage, KeyUsage, KeyUsages, SubjectKeyIdentifier};
use x509_cert::ext::{Extension, ToExtension};
use x509_cert::name::Name;
use x509_cert::spki::{EncodePublicKey, SubjectPublicKeyInfoOwned, SubjectPublicKeyInfoRef};
use x509_cert::{serial_number::SerialNumber, time::Validity, Certificate, TbsCertificate};

/// Something that can sign: a key file, or a key that stays inside the operating system.
pub trait Signer {
    fn certificate(&self) -> &Certificate;
    /// Issuer certificates to embed, if known.
    fn chain(&self) -> &[Certificate];
    /// Signs a digest made with [`KeyKind::hash`]. ECDSA results are DER.
    fn sign_digest(&self, digest: &[u8]) -> Result<Vec<u8>>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    File,
    Windows,
}

/// What the UI lists. Holds nothing secret, so it can be remembered.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Identity {
    /// Hex SHA-256 of the certificate.
    pub id: String,
    pub name: String,
    pub issuer: String,
    pub email: String,
    /// ISO 8601.
    pub expires: String,
    pub source: Source,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub path: Option<PathBuf>,
    #[serde(default)]
    pub expired: bool,
}

impl Identity {
    pub fn describe(cert: &Certificate, source: Source, path: Option<PathBuf>) -> Identity {
        let der = cert.to_der().unwrap_or_default();
        Identity {
            id: crate::keys::Hash::Sha256.digest(&[&der]).iter().map(|b| format!("{b:02x}")).collect(),
            name: display_name(cert.tbs_certificate().subject()),
            issuer: display_name(cert.tbs_certificate().issuer()),
            email: email(cert),
            expires: iso(not_after(cert)),
            source,
            path,
            expired: not_after(cert) < now(),
        }
    }
    /// Remembered entries outlive the day they were stored.
    pub fn refresh(mut self) -> Identity {
        self.expired = self.expires < iso(now());
        self
    }
}

pub(crate) fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
pub(crate) fn iso(secs: i64) -> String {
    feiye_doc::text::date_to_iso(&feiye_doc::text::date_from_unix(secs))
}
pub(crate) fn not_after(c: &Certificate) -> i64 {
    c.tbs_certificate().validity().not_after.to_unix_duration().as_secs() as i64
}
pub(crate) fn not_before(c: &Certificate) -> i64 {
    c.tbs_certificate().validity().not_before.to_unix_duration().as_secs() as i64
}

/// Text of the first attribute with this type, whatever string type it uses.
fn attribute(name: &Name, oid: &str) -> Option<String> {
    let a = name.iter().find(|a| a.oid.to_string() == oid)?;
    let v = a.value.value();
    let s = match a.value.to_der().ok()?.first()? {
        0x1E => String::from_utf16_lossy(&v.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        _ => String::from_utf8_lossy(v).into_owned(),
    };
    Some(s).filter(|s| !s.trim().is_empty())
}
/// Common name, else organisation, else the whole name.
pub(crate) fn display_name(n: &Name) -> String {
    ["2.5.4.3", "2.5.4.10", "2.5.4.11"].iter().find_map(|o| attribute(n, o)).unwrap_or_else(|| n.to_string())
}
pub(crate) fn email(c: &Certificate) -> String {
    let t = c.tbs_certificate();
    attribute(t.subject(), "1.2.840.113549.1.9.1")
        .or_else(|| {
            let san = t.extensions()?.iter().find(|e| e.extn_id.to_string() == "2.5.29.17")?;
            let list = asn1::Reader(san.extn_value.as_bytes()).any().ok()?.children().all().ok()?;
            list.iter().find(|n| n.tag == 0x81).map(|n| String::from_utf8_lossy(n.body).into_owned())
        })
        .unwrap_or_default()
}

enum PrivateKey {
    Rsa(Box<rsa::PrivateKey>),
    P256(p256::ecdsa::SigningKey),
    P384(p384::ecdsa::SigningKey),
}

impl PrivateKey {
    fn from_pkcs8(der: &[u8]) -> Option<PrivateKey> {
        use pkcs8::DecodePrivateKey;
        if let Ok(k) = rsa::PrivateKey::from_pkcs8_der(der) {
            return Some(PrivateKey::Rsa(Box::new(k)));
        }
        if let Ok(k) = p256::ecdsa::SigningKey::from_pkcs8_der(der) {
            return Some(PrivateKey::P256(k));
        }
        p384::ecdsa::SigningKey::from_pkcs8_der(der).ok().map(PrivateKey::P384)
    }
    fn public(&self) -> Option<Vec<u8>> {
        let der = match self {
            PrivateKey::Rsa(k) => k.to_public_key().to_public_key_der(),
            PrivateKey::P256(k) => k.verifying_key().to_public_key_der(),
            PrivateKey::P384(k) => k.verifying_key().to_public_key_der(),
        };
        Some(der.ok()?.as_bytes().to_vec())
    }
}

/// An unlocked key file. Exists only while signing.
pub struct FileIdentity {
    certificate: Certificate,
    chain: Vec<Certificate>,
    key: PrivateKey,
}

impl std::fmt::Debug for FileIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileIdentity").field("name", &display_name(self.certificate.tbs_certificate().subject())).finish()
    }
}

impl FileIdentity {
    pub fn load(path: &Path, password: &str) -> Result<FileIdentity> {
        let size = std::fs::metadata(path)
            .map_err(|_| Error::NotFound(format!("The digital ID file {} cannot be found.", path.display())))?
            .len();
        if size > 10 << 20 {
            return Err(Error::Invalid("This is not a usable digital ID file (.p12 or .pfx).".into()));
        }
        Self::read(&std::fs::read(path)?, password)
    }

    pub fn read(bytes: &[u8], password: &str) -> Result<FileIdentity> {
        let c = pkcs12::read(bytes, password)?;
        let mut certs: Vec<Certificate> = c.certificates.iter().filter_map(|d| Certificate::from_der(d).ok()).collect();
        for k in &c.keys {
            let Some(key) = PrivateKey::from_pkcs8(k) else { continue };
            let Some(public) = key.public() else { continue };
            let info = SubjectPublicKeyInfoOwned::from_der(&public).ok();
            let matches = |c: &Certificate| {
                info.as_ref().is_some_and(|i| i.subject_public_key == c.tbs_certificate().subject_public_key_info().subject_public_key)
            };
            if let Some(i) = certs.iter().position(matches) {
                let certificate = certs.remove(i);
                return Ok(FileIdentity { certificate, chain: certs, key });
            }
        }
        Err(Error::Unsupported(
            "This file holds no private key that Feiye can sign with (RSA, P-256 or P-384) together with its certificate.".into(),
        ))
    }

    pub fn identity(&self, path: &Path) -> Identity {
        Identity::describe(&self.certificate, Source::File, Some(path.to_path_buf()))
    }
}

impl Signer for FileIdentity {
    fn certificate(&self) -> &Certificate {
        &self.certificate
    }
    fn chain(&self) -> &[Certificate] {
        &self.chain
    }
    fn sign_digest(&self, digest: &[u8]) -> Result<Vec<u8>> {
        let fail = |e: rsa::signature::Error| Error::Signature(format!("The key could not sign: {e}"));
        Ok(match &self.key {
            PrivateKey::Rsa(k) => rsa::pkcs1v15::SigningKey::<Sha256>::new((**k).clone()).sign_prehash(digest).map_err(fail)?.to_vec(),
            PrivateKey::P256(k) => {
                let s: p256::ecdsa::Signature = k.sign_prehash(digest).map_err(fail)?;
                s.to_der().as_bytes().to_vec()
            }
            PrivateKey::P384(k) => {
                let s: p384::ecdsa::Signature = k.sign_prehash(digest).map_err(fail)?;
                s.to_der().as_bytes().to_vec()
            }
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewIdentity {
    pub name: String,
    #[serde(default)]
    pub organization: Option<String>,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    /// RSA size (2048, 3072, 4096), or 256 for a P-256 key.
    #[serde(default = "default_bits")]
    pub bits: usize,
    #[serde(default = "default_years")]
    pub years: u32,
}
fn default_bits() -> usize {
    2048
}
fn default_years() -> u32 {
    5
}

struct SelfSigned(Name);

impl BuilderProfile for SelfSigned {
    fn get_issuer(&self, subject: &Name) -> Name {
        subject.clone()
    }
    fn get_subject(&self) -> Name {
        self.0.clone()
    }
    fn build_extensions(
        &self,
        spk: SubjectPublicKeyInfoRef<'_>,
        _issuer: SubjectPublicKeyInfoRef<'_>,
        tbs: &TbsCertificate,
    ) -> x509_cert::builder::Result<Vec<Extension>> {
        let subject = tbs.subject();
        let usage = KeyUsage(KeyUsages::DigitalSignature | KeyUsages::NonRepudiation);
        // Document signing (RFC 9336), Microsoft document signing, e-mail protection.
        let purposes = ["1.3.6.1.5.5.7.3.36", "1.3.6.1.4.1.311.10.3.12", "1.3.6.1.5.5.7.3.4"].map(Oid::new_unwrap);
        let mut v = vec![];
        v.push(SubjectKeyIdentifier::try_from(spk)?.to_extension(subject, &v)?);
        v.push(BasicConstraints { ca: false, path_len_constraint: None }.to_extension(subject, &v)?);
        v.push(usage.to_extension(subject, &v)?);
        v.push(ExtendedKeyUsage(purposes.to_vec()).to_extension(subject, &v)?);
        Ok(v)
    }
}

/// Makes a self-signed certificate and returns the encrypted `.p12` file for it.
pub fn create(new: &NewIdentity, password: &str) -> Result<Vec<u8>> {
    if password.chars().count() < 6 {
        return Err(Error::Invalid("Choose a password with at least 6 characters.".into()));
    }
    if !(1..=30).contains(&new.years) {
        return Err(Error::Invalid("A digital ID can be valid for 1 to 30 years.".into()));
    }
    let subject = subject(new)?;
    let fail = |e: &dyn std::fmt::Display| Error::Signature(format!("The digital ID could not be created: {e}"));
    let mut serial = crate::random::<16>();
    serial[0] = serial[0] & 0x7F | 0x40;
    let days = new.years as u64 * 1461 / 4;
    let build = |spki: SubjectPublicKeyInfoOwned| {
        CertificateBuilder::new(
            SelfSigned(subject.clone()),
            SerialNumber::new(&serial).map_err(|e| fail(&e))?,
            Validity::from_now(Duration::from_secs(days * 86400)).map_err(|e| fail(&e))?,
            spki,
        )
        .map_err(|e| fail(&e))
    };
    use pkcs8::EncodePrivateKey;
    let (cert, key) = match new.bits {
        256 => {
            use p256::elliptic_curve::Generate;
            let k = p256::ecdsa::SigningKey::generate();
            let spki = SubjectPublicKeyInfoOwned::from_key(k.verifying_key()).map_err(|e| fail(&e))?;
            let c = build(spki)?.build::<_, p256::ecdsa::DerSignature>(&k).map_err(|e| fail(&e))?;
            (c, k.to_pkcs8_der().map_err(|e| fail(&e))?)
        }
        2048 | 3072 | 4096 => {
            let mut rng = UnwrapErr(getrandom::SysRng);
            let k = rsa::pkcs1v15::SigningKey::<Sha256>::random(&mut rng, new.bits).map_err(|e| fail(&e))?;
            use rsa::signature::Keypair;
            let spki = SubjectPublicKeyInfoOwned::from_key(&k.verifying_key()).map_err(|e| fail(&e))?;
            let c = build(spki)?.build::<_, rsa::pkcs1v15::Signature>(&k).map_err(|e| fail(&e))?;
            (c, k.to_pkcs8_der().map_err(|e| fail(&e))?)
        }
        _ => return Err(Error::Invalid("Choose a key size of 2048, 3072 or 4096 bits (or 256 for an elliptic curve key).".into())),
    };
    debug_assert!(KeyKind::of(&cert).is_some());
    pkcs12::write(key.as_bytes(), &asn1::encode(&cert)?, new.name.trim(), password)
}

fn subject(n: &NewIdentity) -> Result<Name> {
    let given = |o: &Option<String>| o.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    let mut parts: Vec<Vec<u8>> = vec![];
    let mut add = |oid: &str, tag: u8, v: &str| {
        parts.push(tlv(SET, &[&tlv(SEQUENCE, &[&asn1::oid(&Oid::new_unwrap(oid)), &tlv(tag, &[v.as_bytes()])])]))
    };
    const UTF8: u8 = 0x0C;
    if let Some(c) = given(&n.country) {
        let c = c.to_ascii_uppercase();
        if c.len() != 2 || !c.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err(Error::Invalid("Enter the country as a two-letter code, for example US.".into()));
        }
        add("2.5.4.6", 0x13, &c);
    }
    let name = n.name.trim();
    for (oid, v) in [("2.5.4.10", given(&n.organization)), ("2.5.4.11", given(&n.unit)), ("2.5.4.3", Some(name.to_string()))] {
        let Some(v) = v else { continue };
        if v.chars().count() > 64 || v.is_empty() {
            return Err(Error::Invalid("Enter a name. Names in a digital ID can have at most 64 characters.".into()));
        }
        add(oid, UTF8, &v);
    }
    if let Some(e) = given(&n.email) {
        if !e.is_ascii() || !e.contains('@') || e.contains(char::is_whitespace) {
            return Err(Error::Invalid("That email address is not valid.".into()));
        }
        add("1.2.840.113549.1.9.1", 0x16, &e);
    }
    let der = tlv(SEQUENCE, &parts.iter().map(Vec::as_slice).collect::<Vec<_>>());
    Name::from_der(&der).map_err(|e| Error::Invalid(format!("That name cannot be used: {e}")))
}
