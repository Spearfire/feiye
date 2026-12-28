//! RFC 3161 timestamps: a third party vouching for when a signature existed.
//!
//! Requesting one sends a checksum of the signature (never the document) to the address the
//! user entered. Nothing here runs unless the user asked for a timestamp.

use crate::asn1::{self, integer, tlv, Reader, Tlv, INTEGER, OCTETS, SEQUENCE};
use crate::cms::{Message, Problem};
use crate::keys::Hash;
use feiye_core::{Error, Result};
use std::time::Duration;
use x509_cert::der::asn1::ObjectIdentifier as Oid;
use x509_cert::ext::pkix::ExtendedKeyUsage;
use x509_cert::Certificate;

const TST_INFO: Oid = Oid::new_unwrap("1.2.840.113549.1.9.16.1.4");
const TIME_STAMPING: Oid = Oid::new_unwrap("1.3.6.1.5.5.7.3.8");
const MAX_REPLY: u64 = 1 << 20;

pub struct Timestamp {
    /// Unix seconds.
    pub time: i64,
    pub signer: usize,
    pub certificates: Vec<Certificate>,
    pub hash: Hash,
}

/// Asks `url` to timestamp `data`.
pub fn request(url: &str, data: &[u8]) -> Result<Vec<u8>> {
    feiye_core::net::check()?;
    let lower = url.trim().to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(Error::Invalid("The timestamp server address must start with http:// or https://.".into()));
    }
    let nonce = crate::random::<8>();
    let nonce = asn1::unsigned(&nonce);
    let imprint = tlv(SEQUENCE, &[&Hash::Sha256.identifier(), &tlv(OCTETS, &[&Hash::Sha256.digest(&[data])])]);
    let query = tlv(SEQUENCE, &[&integer(1), &imprint, &nonce, &[1, 1, 0xFF]]);

    let failed = |e: ureq::Error| {
        Error::Signature(format!("The timestamp server could not be used ({e}). Nothing was signed or saved."))
    };
    let agent: ureq::Agent =
        ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(30))).max_redirects(3).build().into();
    let mut reply = agent
        .post(url.trim())
        .header("Content-Type", "application/timestamp-query")
        .header("Accept", "application/timestamp-reply")
        .send(&query[..])
        .map_err(failed)?;
    let reply = reply.body_mut().with_config().limit(MAX_REPLY).read_to_vec().map_err(failed)?;

    let refused = || Error::Signature("The timestamp server sent an unusable reply. Nothing was signed or saved.".into());
    let (reply, _) = asn1::normalise(&reply).map_err(|_| refused())?;
    let mut r = Reader(&reply).expect(SEQUENCE).map_err(|_| refused())?.children();
    let status = r.expect(SEQUENCE).and_then(|s| s.children().any()?.small()).map_err(|_| refused())?;
    if status > 1 {
        return Err(Error::Signature("The timestamp server refused the request. Nothing was signed or saved.".into()));
    }
    let token = r.expect(SEQUENCE).map_err(|_| refused())?.raw.to_vec();
    let info = check(&token, |h| h.digest(&[data])).map_err(|_| refused())?;
    if info.1.as_deref() != Some(&nonce[..]) {
        return Err(refused());
    }
    Ok(token)
}

/// Verifies a token against the data it should cover.
pub fn verify(token: &[u8], digest: impl Fn(Hash) -> Vec<u8>) -> std::result::Result<Timestamp, Problem> {
    check(token, digest).map(|t| t.0)
}

type Checked = (Timestamp, Option<Vec<u8>>);

fn check(token: &[u8], digest: impl Fn(Hash) -> Vec<u8>) -> std::result::Result<Checked, Problem> {
    let broken = |_| Problem::Broken("The timestamp is damaged.");
    let message = Message::parse(token)?;
    let Some(content) = message.content.as_ref().filter(|_| message.content_type == TST_INFO) else {
        return Err(Problem::Broken("The timestamp is damaged."));
    };
    let verified = message.verify(|h| h.digest(&[content]))?;
    let (hash, imprint, time, nonce) = read_info(content).map_err(broken)?;
    let hash = hash.ok_or(Problem::Unsupported("The timestamp uses a checksum that Feiye cannot verify."))?;
    if digest(hash) != imprint {
        return Err(Problem::Broken("The timestamp belongs to something else."));
    }
    let cert = &message.certificates[verified.signer];
    if !matches!(cert.tbs_certificate().get_extension::<ExtendedKeyUsage>(), Ok(Some((_, u))) if u.0.contains(&TIME_STAMPING)) {
        return Err(Problem::Broken("The timestamp was not made by a timestamp authority."));
    }
    let strength = if verified.hash == Hash::Sha1 { Hash::Sha1 } else { hash };
    Ok((Timestamp { time, signer: verified.signer, certificates: message.certificates, hash: strength }, nonce))
}

type Info = (Option<Hash>, Vec<u8>, i64, Option<Vec<u8>>);

fn read_info(content: &[u8]) -> Result<Info> {
    let (der, _) = asn1::normalise(content)?;
    let mut r = Reader(&der).expect(SEQUENCE)?.children();
    r.expect(INTEGER)?;
    r.any()?.oid()?;
    let mut imprint = r.expect(SEQUENCE)?.children();
    let hash = Hash::from_oid(&imprint.expect(SEQUENCE)?.children().any()?.oid()?);
    let digest = imprint.expect(OCTETS)?.body.to_vec();
    r.expect(INTEGER)?;
    let time = generalized_time(&r.expect(0x18)?)?;
    r.optional(SEQUENCE)?;
    r.optional(1)?;
    let nonce = r.optional(INTEGER)?.map(|n| n.raw.to_vec());
    Ok((hash, digest, time, nonce))
}

fn generalized_time(t: &Tlv) -> Result<i64> {
    let bad = || Error::Signature("bad time".into());
    let s = std::str::from_utf8(t.body).map_err(|_| bad())?;
    let s = s.strip_suffix('Z').ok_or_else(bad)?;
    let whole = s.split('.').next().unwrap_or(s);
    let t = chrono::NaiveDateTime::parse_from_str(whole, "%Y%m%d%H%M%S").map_err(|_| bad())?;
    Ok(t.and_utc().timestamp())
}
