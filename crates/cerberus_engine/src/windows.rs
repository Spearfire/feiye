use crate::identity::{Identity, Signer, Source};
use crate::envelope::Wrapping;
use crate::keys::{Hash, KeyKind};
use crate::trust::{Trust, TrustStore};
use core_engine::{Error, Result};
use std::ffi::c_void;
use windows::core::w;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Security::Cryptography::*;
use x509_cert::der::{Decode, Encode};
use x509_cert::Certificate;
use zeroize::Zeroizing;

const EPOCH: i64 = 11_644_473_600;

struct Store(HCERTSTORE);

impl Store {
    fn personal() -> Result<Store> {
        // SAFETY: plain call with a constant name; the handle is closed on drop.
        unsafe { CertOpenSystemStoreW(None, w!("MY")) }
            .map(Store)
            .map_err(|_| Error::Signature("The Windows certificate store cannot be opened.".into()))
    }

    fn memory(certs: &[Certificate]) -> Option<Store> {
        // SAFETY: an empty in-memory store; the handle is closed on drop.
        let s = unsafe { CertOpenStore(CERT_STORE_PROV_MEMORY, CERT_QUERY_ENCODING_TYPE(0), None, CERT_OPEN_STORE_FLAGS(0), None) };
        let s = Store(s.ok()?);
        for c in certs {
            let der = c.to_der().ok()?;
            // SAFETY: Windows copies the bytes. A certificate it rejects is simply not available.
            let _ = unsafe {
                CertAddEncodedCertificateToStore(Some(s.0), X509_ASN_ENCODING, &der, CERT_STORE_ADD_REPLACE_EXISTING, None)
            };
        }
        Some(s)
    }

    fn find<T>(&self, mut f: impl FnMut(*const CERT_CONTEXT, Certificate) -> Option<T>) -> Option<T> {
        let mut at: *const CERT_CONTEXT = std::ptr::null();
        loop {
            // SAFETY: `at` is null or came from the previous call, which this call releases.
            at = unsafe { CertEnumCertificatesInStore(self.0, Some(at)) };
            if at.is_null() {
                return None;
            }
            // SAFETY: a context returned by Windows describes its own valid buffer.
            let der = unsafe { std::slice::from_raw_parts((*at).pbCertEncoded, (*at).cbCertEncoded as usize) };
            let Ok(cert) = Certificate::from_der(der) else { continue };
            if let Some(found) = f(at, cert) {
                // SAFETY: leaving the loop early leaves this context for us to release.
                let _ = unsafe { CertFreeCertificateContext(Some(at)) };
                return Some(found);
            }
        }
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        // SAFETY: opened by us, closed once.
        let _ = unsafe { CertCloseStore(Some(self.0), 0) };
    }
}

pub fn identities() -> Result<Vec<Identity>> {
    let mut out = vec![];
    Store::personal()?.find(|context, cert| {
        let mut size = 0;
        // SAFETY: only asks for the size. Unlike opening the key this never prompts.
        let has_key =
            unsafe { CertGetCertificateContextProperty(context, CERT_KEY_PROV_INFO_PROP_ID, None, &mut size) }.is_ok();
        if has_key && KeyKind::of(&cert).is_some() {
            out.push(Identity::describe(&cert, Source::Windows, None));
        }
        None::<()>
    });
    Ok(out)
}

pub struct SystemIdentity {
    context: *const CERT_CONTEXT,
    certificate: Certificate,
}

impl SystemIdentity {
    pub fn find(id: &str) -> Result<SystemIdentity> {
        Store::personal()?
            .find(|context, certificate| {
                (Identity::describe(&certificate, Source::Windows, None).id == id).then(|| SystemIdentity {
                    // SAFETY: adds a reference that `drop` releases.
                    context: unsafe { CertDuplicateCertificateContext(Some(context)) },
                    certificate,
                })
            })
            .ok_or_else(|| Error::NotFound("That certificate is no longer in the Windows certificate store.".into()))
    }
}

impl Drop for SystemIdentity {
    fn drop(&mut self) {
        // SAFETY: our own reference, released once.
        let _ = unsafe { CertFreeCertificateContext(Some(self.context)) };
    }
}

/// Certificates of other people that Windows keeps.
pub fn contacts() -> Vec<Identity> {
    // SAFETY: plain call with a constant name; the handle is closed on drop.
    let Ok(store) = (unsafe { CertOpenSystemStoreW(None, w!("AddressBook")) }).map(Store) else { return vec![] };
    let mut out = vec![];
    store.find(|_, cert| {
        out.push(Identity::describe(&cert, Source::Windows, None));
        None::<()>
    });
    out
}

struct Key {
    handle: NCRYPT_KEY_HANDLE,
    ours: bool,
}

impl Key {
    fn of(context: *const CERT_CONTEXT) -> windows::core::Result<Key> {
        let mut handle = HCRYPTPROV_OR_NCRYPT_KEY_HANDLE::default();
        let mut ours = windows::core::BOOL(0);
        // SAFETY: the context is alive and the out pointers are locals.
        unsafe {
            CryptAcquireCertificatePrivateKey(context, CRYPT_ACQUIRE_ONLY_NCRYPT_KEY_FLAG, None, &mut handle, None, Some(&mut ours))
        }?;
        Ok(Key { handle: NCRYPT_KEY_HANDLE(handle.0), ours: ours.as_bool() })
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        if self.ours {
            // SAFETY: Windows told us to release this handle.
            let _ = unsafe { NCryptFreeObject(self.handle.into()) };
        }
    }
}

impl Signer for SystemIdentity {
    fn certificate(&self) -> &Certificate {
        &self.certificate
    }
    fn chain(&self) -> &[Certificate] {
        &[]
    }

    fn unwrap_key(&self, wrapped: &[u8], how: Wrapping) -> Result<Zeroizing<Vec<u8>>> {
        let failed = |e: windows::core::Error| Error::Signature(format!("Windows did not open the document with this certificate: {}", e.message()));
        let key = Key::of(self.context).map_err(failed)?;
        let padding = |hash| BCRYPT_OAEP_PADDING_INFO { pszAlgId: hash, ..Default::default() };
        let oaep = match how {
            Wrapping::Pkcs1 => None,
            Wrapping::Oaep(Hash::Sha1) => Some(padding(w!("SHA1"))),
            Wrapping::Oaep(Hash::Sha256) => Some(padding(w!("SHA256"))),
            Wrapping::Oaep(Hash::Sha384) => Some(padding(w!("SHA384"))),
            Wrapping::Oaep(Hash::Sha512) => Some(padding(w!("SHA512"))),
        };
        let info = oaep.as_ref().map(|p| p as *const _ as *const c_void);
        let flags = if info.is_some() { NCRYPT_PAD_OAEP_FLAG } else { NCRYPT_PAD_PKCS1_FLAG };
        let mut size = 0;
        // SAFETY: first call asks for the size, second fills a buffer of that size.
        unsafe { NCryptDecrypt(key.handle, Some(wrapped), info, None, &mut size, flags) }.map_err(failed)?;
        let mut out = Zeroizing::new(vec![0; size as usize]);
        unsafe { NCryptDecrypt(key.handle, Some(wrapped), info, Some(&mut out), &mut size, flags) }.map_err(failed)?;
        out.truncate(size as usize);
        Ok(out)
    }

    fn sign_digest(&self, digest: &[u8]) -> Result<Vec<u8>> {
        let kind = KeyKind::of(&self.certificate)
            .ok_or_else(|| Error::Unsupported("Feiye cannot sign with this kind of key.".into()))?;
        let failed = |e: windows::core::Error| {
            Error::Signature(format!("Windows did not sign with this certificate: {}", e.message()))
        };
        let key = Key::of(self.context).map_err(failed)?;

        let padding = BCRYPT_PKCS1_PADDING_INFO { pszAlgId: w!("SHA256") };
        let (info, flags) = match kind {
            KeyKind::Rsa => (Some(&padding as *const _ as *const c_void), NCRYPT_PAD_PKCS1_FLAG),
            KeyKind::P256 | KeyKind::P384 => (None, NCRYPT_FLAGS(0)),
        };
        let mut size = 0;
        // SAFETY: first call asks for the size, second fills a buffer of that size.
        unsafe { NCryptSignHash(key.handle, info, digest, None, &mut size, flags) }.map_err(failed)?;
        let mut out = vec![0; size as usize];
        unsafe { NCryptSignHash(key.handle, info, digest, Some(&mut out), &mut size, flags) }.map_err(failed)?;
        out.truncate(size as usize);

        if kind != KeyKind::Rsa {
            out = crate::asn1::ecdsa_der(&out);
        }
        match crate::keys::verify(&self.certificate, kind.padding(), kind.hash(), digest, &out) {
            Ok(true) => Ok(out),
            _ => Err(Error::Signature("Windows returned a signature that does not match the certificate.".into())),
        }
    }
}

pub struct SystemStore;

struct Chain(*mut CERT_CHAIN_CONTEXT);

impl Drop for Chain {
    fn drop(&mut self) {
        // SAFETY: returned by CertGetCertificateChain, released once.
        unsafe { CertFreeCertificateChain(self.0) }
    }
}

/// Whether a certificate in this chain was revoked by then. Windows itself only says that one is revoked now.
fn revoked_by(chain: &Chain, at: i64) -> bool {
    // SAFETY: Windows fills every array and pointer it returns, and marks what is missing with null.
    unsafe {
        let c = &*chain.0;
        for i in 0..c.cChain as usize {
            let simple = &**c.rgpChain.add(i);
            for j in 0..simple.cElement as usize {
                let e = &**simple.rgpElement.add(j);
                if e.TrustStatus.dwErrorStatus & CERT_TRUST_IS_REVOKED == 0 {
                    continue;
                }
                let entry = e.pRevocationInfo.as_ref().and_then(|r| r.pCrlInfo.as_ref()).and_then(|l| l.pCrlEntry.as_ref());
                let Some(entry) = entry else { return true };
                let t = entry.RevocationDate;
                let seconds = (((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) / 10_000_000) as i64 - EPOCH;
                if seconds <= at {
                    return true;
                }
            }
        }
        false
    }
}

impl TrustStore for SystemStore {
    fn issuer(&self, certificate: &Certificate) -> Option<Certificate> {
        [w!("ROOT"), w!("CA")].into_iter().find_map(|name| {
            // SAFETY: plain call with a constant name; the handle is closed on drop.
            let store = unsafe { CertOpenSystemStoreW(None, name) }.map(Store).ok()?;
            store.find(|_, c| crate::keys::issued_by(certificate, &c).then_some(c))
        })
    }

    fn evaluate(&self, certificate: &Certificate, others: &[Certificate], at: i64) -> Option<Trust> {
        let extra = Store::memory(others)?;
        let der = certificate.to_der().ok()?;
        let ticks = u64::try_from(at.checked_add(EPOCH)?.checked_mul(10_000_000)?).ok()?;
        let time = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
        let para = CERT_CHAIN_PARA { cbSize: size_of::<CERT_CHAIN_PARA>() as u32, ..Default::default() };
        // Opening a document must not contact anybody, so only what Windows already knows counts.
        let mut flags = CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL
            | CERT_CHAIN_REVOCATION_CHECK_CACHE_ONLY
            | CERT_CHAIN_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT
            | CERT_CHAIN_DISABLE_AIA;
        if core_engine::net::check().is_err() {
            flags |= CERT_CHAIN_DISABLE_AUTH_ROOT_AUTO_UPDATE;
        }
        let mut chain = std::ptr::null_mut();
        // SAFETY: every pointer refers to a local that outlives the call.
        unsafe {
            let context = CertCreateCertificateContext(X509_ASN_ENCODING, &der);
            if context.is_null() {
                return None;
            }
            let made = CertGetCertificateChain(None, context, Some(&time), Some(extra.0), &para, flags, None, &mut chain);
            let _ = CertFreeCertificateContext(Some(context));
            made.ok()?;
        }
        if chain.is_null() {
            return None;
        }
        let chain = Chain(chain);
        // SAFETY: not null, and alive until `chain` is dropped.
        let mut errors = unsafe { (*chain.0).TrustStatus.dwErrorStatus };
        if errors & CERT_TRUST_IS_REVOKED != 0 && revoked_by(&chain, at) {
            return Some(Trust::Revoked);
        }
        errors &= !(CERT_TRUST_IS_REVOKED | CERT_TRUST_REVOCATION_STATUS_UNKNOWN | CERT_TRUST_IS_OFFLINE_REVOCATION | CERT_TRUST_IS_NOT_TIME_NESTED);
        match errors {
            0 => Some(Trust::Trusted),
            CERT_TRUST_IS_NOT_TIME_VALID => Some(Trust::Expired),
            _ => None,
        }
    }
}
