//! Finds the newest Feiye and makes sure that it is genuine.
//!
//! Where to look and whose signature counts are the settings of the app's own updater, so the
//! two can never disagree.

use base64::{engine::general_purpose::STANDARD, Engine};
use minisign_verify::{PublicKey, Signature};
use serde_json::Value;
use std::io::Read;
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig};

const APP: &str = include_str!("../../desktop/src-tauri/tauri.conf.json");
/// Far more than an installer takes.
const MAX_SIZE: u64 = 1 << 30;

/// Written for the person installing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
    #[error("This installer was built without an update channel.")]
    NoChannel,
    #[error("No version has been published yet.")]
    NothingPublished,
    #[error("The download did not work. Check your internet connection and try again.")]
    Offline,
    #[error("The download is damaged or does not come from the makers of Feiye, so it was not opened.")]
    NotGenuine,
    #[error("Windows did not let the installer start. A virus scanner may have stopped it.")]
    NotStarted,
}

pub struct Channel {
    pub endpoint: String,
    /// As in the settings: the public key file in Base64.
    pub key: String,
}

impl Channel {
    pub fn of_the_app() -> Result<Self, Problem> {
        let settings: Value = serde_json::from_str(APP).map_err(|_| Problem::NoChannel)?;
        let updater = &settings["plugins"]["updater"];
        let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(String::from).ok_or(Problem::NoChannel);
        Ok(Channel { endpoint: text(&updater["endpoints"][0])?, key: text(&updater["pubkey"])? })
    }

    /// The newest installer, checked. `progress` gets the share that has arrived.
    pub fn newest(&self, progress: impl Fn(f64)) -> Result<Vec<u8>, Problem> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
            .build()
            .into();
        let list = agent.get(&self.endpoint).call().map_err(|e| match e {
            ureq::Error::StatusCode(404) => Problem::NothingPublished,
            _ => Problem::Offline,
        })?;
        let list = list.into_body().read_to_string().map_err(|_| Problem::Offline)?;
        let list: Value = serde_json::from_str(&list).map_err(|_| Problem::Offline)?;
        let file = &list["platforms"]["windows-x86_64"];
        let (Some(url), Some(signature)) = (file["url"].as_str(), file["signature"].as_str()) else {
            return Err(Problem::NothingPublished);
        };

        let answer = agent.get(url).call().map_err(|_| Problem::Offline)?;
        let size = answer.body().content_length();
        let mut from = answer.into_body().into_reader().take(MAX_SIZE);
        let mut data = vec![];
        let mut part = vec![0; 1 << 16];
        loop {
            match from.read(&mut part).map_err(|_| Problem::Offline)? {
                0 => break,
                n => data.extend_from_slice(&part[..n]),
            }
            if let Some(size) = size.filter(|s| *s > 0) {
                progress(data.len() as f64 / size as f64);
            }
        }
        if size.is_some_and(|s| s != data.len() as u64) {
            return Err(Problem::Offline);
        }
        self.genuine(&data, signature).then_some(data).ok_or(Problem::NotGenuine)
    }

    fn genuine(&self, data: &[u8], signature: &str) -> bool {
        let text = |s: &str| String::from_utf8(STANDARD.decode(s.trim()).ok()?).ok();
        let check = || {
            let key = PublicKey::decode(&text(&self.key)?).ok()?;
            let signature = Signature::decode(&text(signature)?).ok()?;
            key.verify(data, &signature, true).ok()
        };
        check().is_some()
    }
}
