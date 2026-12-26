//! Reading and writing PKCS#12 (`.p12`, `.pfx`) key files.

use crate::asn1::{self, context, normalise, tlv, Reader, Tlv, OCTETS, OID, SEQUENCE, SET};
use crate::keys::Hash;
use cbc::cipher::{block_padding::Pkcs7, BlockModeDecrypt, KeyIvInit};
use hmac::{Hmac, KeyInit, Mac};
use pkcs5::pbes2;
use feiye_core::{Error, Result};
use x509_cert::der::asn1::ObjectIdentifier as Oid;
use x509_cert::der::{Decode, Encode};
use zeroize::Zeroizing;

const DATA: Oid = Oid::new_unwrap("1.2.840.113549.1.7.1");
const ENCRYPTED: Oid = Oid::new_unwrap("1.2.840.113549.1.7.6");
const KEY_BAG: Oid = Oid::new_unwrap("1.2.840.113549.1.12.10.1.1");
const SHROUDED_KEY_BAG: Oid = Oid::new_unwrap("1.2.840.113549.1.12.10.1.2");
const CERT_BAG: Oid = Oid::new_unwrap("1.2.840.113549.1.12.10.1.3");
const X509: Oid = Oid::new_unwrap("1.2.840.113549.1.9.22.1");
const LOCAL_KEY_ID: Oid = Oid::new_unwrap("1.2.840.113549.1.9.21");
const FRIENDLY_NAME: Oid = Oid::new_unwrap("1.2.840.113549.1.9.20");

/// Key stretching a file may demand before we call it hostile.
const MAX_ITERATIONS: u32 = 10_000_000;
const WRITE_ITERATIONS: u32 = 600_000;
const WRITE_MAC_ITERATIONS: u32 = 10_000;

fn damaged() -> Error {
    Error::Invalid("This is not a usable digital ID file (.p12 or .pfx).".into())
}

#[derive(Default)]
pub struct Contents {
    /// PKCS#8 private keys.
    pub keys: Vec<Zeroizing<Vec<u8>>>,
    pub certificates: Vec<Vec<u8>>,
}

pub fn read(bytes: &[u8], password: &str) -> Result<Contents> {
    let (der, _) = normalise(bytes).map_err(|_| damaged())?;
    parse(&der, password).map_err(|e| if matches!(e, Error::Signature(_)) { damaged() } else { e })
}

fn parse(der: &[u8], password: &str) -> Result<Contents> {
    let mut pfx = Reader(der).expect(SEQUENCE)?.children();
    if pfx.any()?.small()? != 3 {
        return Err(damaged());
    }
    let mut auth = pfx.expect(SEQUENCE)?.children();
    if auth.any()?.oid()? != DATA {
        return Err(Error::Unsupported("Digital ID files protected with a public key are not supported.".into()));
    }
    let safe = auth.expect(context(0))?.children().expect(OCTETS)?.body;
    if let Some(mac) = pfx.optional(SEQUENCE)? {
        check_mac(&mac, safe, password)?;
    }
    let (safe, _) = normalise(safe)?;
    let mut out = Contents::default();
    for info in Reader(&safe).expect(SEQUENCE)?.children().all()? {
        let mut info = info.children();
        let kind = info.any()?.oid()?;
        let content = info.expect(context(0))?.children().any()?;
        let plain = if kind == DATA {
            Zeroizing::new(content.body.to_vec())
        } else if kind == ENCRYPTED {
            let mut e = content.children();
            e.any()?;
            let mut e = e.expect(SEQUENCE)?.children();
            e.any()?;
            let alg = e.expect(SEQUENCE)?;
            let data = e.any()?;
            // `[0] IMPLICIT OCTET STRING`, possibly in pieces.
            let joined = if data.tag == context(0) {
                data.children().all()?.iter().flat_map(|p| p.body.to_vec()).collect()
            } else {
                data.body.to_vec()
            };
            decrypt(&alg, password, &joined)?
        } else {
            continue;
        };
        let (plain, _) = normalise(&plain).map(|(p, r)| (Zeroizing::new(p), r.len()))?;
        for bag in Reader(&plain).expect(SEQUENCE)?.children().all()? {
            read_bag(&bag, password, &mut out)?;
        }
    }
    Ok(out)
}

fn read_bag(bag: &Tlv, password: &str, out: &mut Contents) -> Result<()> {
    let mut b = bag.children();
    let kind = b.any()?.oid()?;
    let value = b.expect(context(0))?.children().any()?;
    if kind == KEY_BAG {
        out.keys.push(Zeroizing::new(value.raw.to_vec()));
    } else if kind == SHROUDED_KEY_BAG {
        let mut v = value.children();
        let alg = v.expect(SEQUENCE)?;
        out.keys.push(decrypt(&alg, password, v.expect(OCTETS)?.body)?);
    } else if kind == CERT_BAG {
        let mut v = value.children();
        if v.any()?.oid()? == X509 {
            out.certificates.push(v.expect(context(0))?.children().expect(OCTETS)?.body.to_vec());
        }
    }
    Ok(())
}

fn check_mac(mac: &Tlv, data: &[u8], password: &str) -> Result<()> {
    let mut m = mac.children();
    let mut info = m.expect(SEQUENCE)?.children();
    let alg = info.expect(SEQUENCE)?.children().any()?.oid()?;
    let expected = info.expect(OCTETS)?.body;
    let salt = m.expect(OCTETS)?.body;
    let rounds = m.optional(asn1::INTEGER)?.map_or(Ok(1), |t| t.small())?;
    // Newer MAC schemes are not needed to read the file: a wrong password still fails to decrypt.
    let Some(hash) = Hash::from_oid(&alg) else { return Ok(()) };
    let size = hash.digest(&[]).len();
    for p in password_forms(password) {
        let key = derive(hash, &p, salt, 3, iterations(rounds)?, size);
        if hmac_matches(hash, &key, data, expected) {
            return Ok(());
        }
    }
    Err(Error::BadPassword)
}

fn iterations(n: u64) -> Result<u32> {
    u32::try_from(n).ok().filter(|n| (1..=MAX_ITERATIONS).contains(n)).ok_or_else(damaged)
}

/// PKCS#12 passwords are UTF-16 with a terminator. Writers disagree about the empty one.
fn password_forms(p: &str) -> Vec<Zeroizing<Vec<u8>>> {
    let mut v: Vec<u8> = p.encode_utf16().flat_map(u16::to_be_bytes).collect();
    v.extend([0, 0]);
    let mut forms = vec![Zeroizing::new(v)];
    if p.is_empty() {
        forms.push(Zeroizing::new(vec![]));
    }
    forms
}

fn hmac_matches(hash: Hash, key: &[u8], data: &[u8], expected: &[u8]) -> bool {
    fn go<M: Mac + KeyInit>(key: &[u8], data: &[u8], expected: &[u8]) -> bool {
        <M as KeyInit>::new_from_slice(key).is_ok_and(|m| m.chain_update(data).verify_slice(expected).is_ok())
    }
    match hash {
        Hash::Sha1 => go::<Hmac<sha1::Sha1>>(key, data, expected),
        Hash::Sha256 => go::<Hmac<sha2::Sha256>>(key, data, expected),
        Hash::Sha384 => go::<Hmac<sha2::Sha384>>(key, data, expected),
        Hash::Sha512 => go::<Hmac<sha2::Sha512>>(key, data, expected),
    }
}

/// RFC 7292 appendix B.2. `id`: 1 = key, 2 = IV, 3 = MAC key.
fn derive(hash: Hash, password: &[u8], salt: &[u8], id: u8, rounds: u32, size: usize) -> Zeroizing<Vec<u8>> {
    let block = if matches!(hash, Hash::Sha384 | Hash::Sha512) { 128 } else { 64 };
    let fill = |b: &[u8]| -> Vec<u8> {
        b.iter().copied().cycle().take(if b.is_empty() { 0 } else { b.len().div_ceil(block) * block }).collect()
    };
    let mut state = Zeroizing::new([fill(salt), fill(password)].concat());
    let mut out = Zeroizing::new(Vec::with_capacity(size + 64));
    while out.len() < size {
        let mut a = Zeroizing::new(hash.digest(&[&vec![id; block], &state]));
        for _ in 1..rounds {
            *a = hash.digest(&[&a]);
        }
        out.extend_from_slice(&a);
        for chunk in state.chunks_mut(block) {
            let mut carry = 1u16;
            for (i, x) in chunk.iter_mut().enumerate().rev() {
                carry += *x as u16 + a[i % a.len()] as u16;
                *x = carry as u8;
                carry >>= 8;
            }
        }
    }
    out.truncate(size);
    out
}

fn decrypt(alg: &Tlv, password: &str, data: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let mut a = alg.children();
    let oid = a.any()?.oid()?.to_string();
    if oid == "1.2.840.113549.1.5.13" {
        let scheme = pkcs5::EncryptionScheme::from_der(alg.raw)
            .map_err(|_| Error::Unsupported("This digital ID file uses encryption that Feiye does not support.".into()))?;
        let affordable = scheme.pbes2().is_some_and(|p| match &p.kdf {
            pbes2::Kdf::Pbkdf2(k) => k.iteration_count <= MAX_ITERATIONS,
            pbes2::Kdf::Scrypt(k) => k.cost_parameter.saturating_mul(k.block_size as u64 * k.parallelization as u64) <= 1 << 24,
            _ => false,
        });
        if !affordable {
            return Err(damaged());
        }
        return scheme.decrypt(password, data).map(Zeroizing::new).map_err(|_| Error::BadPassword);
    }
    let mut p = a.expect(SEQUENCE)?.children();
    let salt = p.expect(OCTETS)?.body;
    let rounds = iterations(p.any()?.small()?)?;
    for form in password_forms(password) {
        let key = |n| derive(Hash::Sha1, &form, salt, 1, rounds, n);
        let iv = derive(Hash::Sha1, &form, salt, 2, rounds, 8);
        let plain = match oid.as_str() {
            "1.2.840.113549.1.12.1.3" => cbc::Decryptor::<des::TdesEde3>::new_from_slices(&key(24), &iv)
                .ok()
                .and_then(|d| d.decrypt_padded_vec::<Pkcs7>(data).ok()),
            "1.2.840.113549.1.12.1.5" => rc2_cbc(&key(16), &iv, data),
            "1.2.840.113549.1.12.1.6" => rc2_cbc(&key(5), &iv, data),
            _ => return Err(Error::Unsupported("This digital ID file uses encryption that Feiye does not support.".into())),
        };
        if let Some(p) = plain {
            return Ok(Zeroizing::new(p));
        }
    }
    Err(Error::BadPassword)
}

fn rc2_cbc(key: &[u8], iv: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    use cbc::cipher::InnerIvInit;
    let cipher = rc2::Rc2::new_with_eff_key_len(key, key.len() * 8);
    cbc::Decryptor::inner_iv_slice_init(cipher, iv).ok()?.decrypt_padded_vec::<Pkcs7>(data).ok()
}

/// Writes one key and its certificate with AES-256 and SHA-256, which current Windows,
/// macOS, OpenSSL and Acrobat all read.
pub fn write(key: &[u8], certificate: &[u8], name: &str, password: &str) -> Result<Vec<u8>> {
    let id = Hash::Sha256.digest(&[certificate]);
    let label: Vec<u8> = name.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let attribute = |o: &Oid, v: Vec<u8>| tlv(SEQUENCE, &[&asn1::oid(o), &tlv(SET, &[&v])]);
    let attributes =
        asn1::set(SET, vec![attribute(&LOCAL_KEY_ID, tlv(OCTETS, &[&id])), attribute(&FRIENDLY_NAME, tlv(0x1E, &[&label]))]);
    let bag = |kind: &Oid, value: &[u8]| {
        tlv(SEQUENCE, &[&tlv(SEQUENCE, &[&asn1::oid(kind), &tlv(context(0), &[value]), &attributes])])
    };
    let encrypt = |plain: &[u8]| -> Result<(Vec<u8>, Vec<u8>)> {
        let fail = |_| Error::Invalid("The digital ID could not be encrypted.".into());
        let p = pbes2::Parameters::generate_pbkdf2_sha256_aes256cbc(WRITE_ITERATIONS, &crate::random::<16>(), crate::random())
            .map_err(fail)?;
        let data = p.encrypt(password, plain).map_err(fail)?;
        let alg = pkcs5::EncryptionScheme::Pbes2(p).to_der().map_err(|_| damaged())?;
        Ok((alg, data))
    };

    let cert_bag = tlv(SEQUENCE, &[&asn1::oid(&X509), &tlv(context(0), &[&tlv(OCTETS, &[certificate])])]);
    let (alg, data) = encrypt(&bag(&CERT_BAG, &cert_bag))?;
    let encrypted = tlv(
        SEQUENCE,
        &[&asn1::integer(0), &tlv(SEQUENCE, &[&asn1::oid(&DATA), &alg, &tlv(0x80, &[&data])])],
    );
    let (alg, data) = encrypt(key)?;
    let keys = bag(&SHROUDED_KEY_BAG, &tlv(SEQUENCE, &[&alg, &tlv(OCTETS, &[&data])]));

    let info = |kind: &Oid, content: &[u8]| tlv(SEQUENCE, &[&asn1::oid(kind), &tlv(context(0), &[content])]);
    let safe = tlv(SEQUENCE, &[&info(&ENCRYPTED, &encrypted), &info(&DATA, &tlv(OCTETS, &[&keys]))]);

    let salt = crate::random::<16>();
    let mac_key = derive(Hash::Sha256, &password_forms(password)[0], &salt, 3, WRITE_MAC_ITERATIONS, 32);
    let mac = <Hmac<sha2::Sha256> as KeyInit>::new_from_slice(&mac_key)
        .map_err(|_| damaged())?
        .chain_update(&safe)
        .finalize()
        .into_bytes();
    let sha256 = tlv(SEQUENCE, &[&tlv(OID, &[Hash::Sha256.oid().as_bytes()]), &[5, 0]]);
    let mac_data = tlv(
        SEQUENCE,
        &[&tlv(SEQUENCE, &[&sha256, &tlv(OCTETS, &[&mac])]), &tlv(OCTETS, &[&salt]), &asn1::integer(WRITE_MAC_ITERATIONS)],
    );
    Ok(tlv(SEQUENCE, &[&asn1::integer(3), &info(&DATA, &tlv(OCTETS, &[&safe])), &mac_data]))
}
