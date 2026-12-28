//! The Windows certificate stores: identities the user already has, and trusted roots.
//!
//! The only platform-specific file of this crate. It plugs in through [`Signer`] and
//! [`TrustStore`]; private keys stay inside Windows (or the smart card) and only sign.

use crate::identity::{Identity, Signer, Source};
use crate::keys::KeyKind;
use crate::trust::{Trust, TrustStore};
use feiye_core::{Error, Result};
use std::ffi::c_void;
use windows::core::w;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Security::Cryptography::*;
use x509_cert::der::{Decode, Encode};
use x509_cert::Certificate;

/// Seconds between 1601 and 1970.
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

    /// Calls `f` for each certificate until it returns something.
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

/// Certificates of the current user that come with a private key.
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

/// An identity whose key stays in Windows.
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

struct Key {
    handle: NCRYPT_KEY_HANDLE,
    ours: bool,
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

    fn sign_digest(&self, digest: &[u8]) -> Result<Vec<u8>> {
        let kind = KeyKind::of(&self.certificate)
            .ok_or_else(|| Error::Unsupported("Feiye cannot sign with this kind of key.".into()))?;
        let failed = |e: windows::core::Error| {
            Error::Signature(format!("Windows did not sign with this certificate: {}", e.message()))
        };
        let mut handle = HCRYPTPROV_OR_NCRYPT_KEY_HANDLE::default();
        let mut ours = windows::core::BOOL(0);
        // SAFETY: the context is alive and the out pointers are locals.
        unsafe {
            CryptAcquireCertificatePrivateKey(
                self.context,
                CRYPT_ACQUIRE_ONLY_NCRYPT_KEY_FLAG,
                None,
                &mut handle,
                None,
                Some(&mut ours),
            )
        }
        .map_err(failed)?;
        let key = Key { handle: NCRYPT_KEY_HANDLE(handle.0), ours: ours.as_bool() };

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

        // CNG returns the two ECDSA numbers side by side; signatures in PDF use DER.
        if kind != KeyKind::Rsa {
            out = crate::asn1::ecdsa_der(&out);
        }
        // A provider that ignores the padding request must not produce a broken file.
        match crate::keys::verify(&self.certificate, kind.padding(), kind.hash(), digest, &out) {
            Ok(true) => Ok(out),
            _ => Err(Error::Signature("Windows returned a signature that does not match the certificate.".into())),
        }
    }
}

/// Trust as configured in Windows, by the user or the organisation.
pub struct SystemStore;

struct Chain(*mut CERT_CHAIN_CONTEXT);

impl Drop for Chain {
    fn drop(&mut self) {
        // SAFETY: returned by CertGetCertificateChain, released once.
        unsafe { CertFreeCertificateChain(self.0) }
    }
}

impl TrustStore for SystemStore {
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
        // Windows may still fetch its own list of authorities, except in lockdown.
        if feiye_core::net::check().is_err() {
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
        if errors & CERT_TRUST_IS_REVOKED != 0 {
            return Some(Trust::Revoked);
        }
        // Not knowing about revocation is normal without going online.
        errors &= !(CERT_TRUST_REVOCATION_STATUS_UNKNOWN | CERT_TRUST_IS_OFFLINE_REVOCATION | CERT_TRUST_IS_NOT_TIME_NESTED);
        match errors {
            0 => Some(Trust::Trusted),
            CERT_TRUST_IS_NOT_TIME_VALID => Some(Trust::Expired),
            _ => None,
        }
    }
}
