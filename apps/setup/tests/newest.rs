//! A small server plays the part of the releases page.
use feiye_setup::{Channel, Problem};
use std::cell::Cell;
use std::io::{Read, Write};
use std::net::TcpListener;

/// Made for this test. Nobody has the private half any more.
const KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEQxOEI3NEExRDA3MDk2RTYKUldUbWxuRFFvWFNMMFZSLzZXTmN3RTd5MTRUdnlBWnZnSjY0SVFkTWs5eURnamw2VWlCaHdua0UK";
const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUbWxuRFFvWFNMMGE2NmY2dXRuaGx1VFQwdmF5VWFaOGpkb2I0VEFFVGVRWS9ZQkkzcVNpSWg1U0w5cytqQ1FsMzh2RE8zeXNlMjh4Rlh3SWlyeEFKUkZpT1JzR2p0V2drPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4MzM3NzE3CWZpbGU6c2FtcGxlLmJpbgpPczJkL2pmWUlONWFBdVNJOUdVV29HNXVtazh1QjUwMnM2eEdzemVWbEt6T0t4ZzRXcDN2N0FmTnZkSUVialZEK2ZGS1lSRWJwNEtWdElKYmdySmVBdz09Cg==";
const INSTALLER: &str = "not really an installer";

/// `list` is what /latest.json says, with HERE for the address of the server.
fn publish(list: Option<String>, installer: &'static str) -> Channel {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let here = format!("http://{}", server.local_addr().unwrap());
    let list = list.map(|l| l.replace("HERE", &here));
    std::thread::spawn(move || {
        for mut s in server.incoming().flatten() {
            let mut asked = [0; 4096];
            let n = s.read(&mut asked).unwrap_or(0);
            let body = match String::from_utf8_lossy(&asked[..n]).split(' ').nth(1) {
                Some("/latest.json") => list.as_deref(),
                Some("/Feiye.exe") => Some(installer),
                _ => None,
            };
            let status = if body.is_some() { "200 OK" } else { "404 Not Found" };
            let body = body.unwrap_or_default();
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    Channel { endpoint: format!("{here}/latest.json"), key: KEY.into() }
}

fn list() -> Option<String> {
    Some(format!(r#"{{ "version": "9.9.9", "platforms": {{ "windows-x86_64": {{ "url": "HERE/Feiye.exe", "signature": "{SIGNATURE}" }} }} }}"#))
}

#[test]
fn brings_the_newest_installer() {
    let arrived = Cell::new(0.0);
    let data = publish(list(), INSTALLER).newest(|share| arrived.set(share)).unwrap();
    assert_eq!(data, INSTALLER.as_bytes());
    assert_eq!(arrived.get(), 1.0);
}

#[test]
fn a_changed_installer_is_refused() {
    assert_eq!(publish(list(), "not really an installer!").newest(|_| {}), Err(Problem::NotGenuine));
    let mut other = publish(list(), INSTALLER);
    other.key.clear();
    assert_eq!(other.newest(|_| {}), Err(Problem::NotGenuine));
}

#[test]
fn says_what_is_wrong() {
    assert_eq!(publish(None, INSTALLER).newest(|_| {}), Err(Problem::NothingPublished));
    assert_eq!(publish(Some(r#"{ "platforms": {} }"#.into()), INSTALLER).newest(|_| {}), Err(Problem::NothingPublished));
    let nobody = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let channel = Channel { endpoint: format!("http://{nobody}/latest.json"), key: KEY.into() };
    assert_eq!(channel.newest(|_| {}), Err(Problem::Offline));
}
