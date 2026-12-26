mod common;
use common::dump;
use feiye_security::identity::{create, FileIdentity, NewIdentity, Signer};
use std::path::{Path, PathBuf};

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)
}
fn new(bits: usize) -> NewIdentity {
    NewIdentity {
        name: "Ada Lövelace, PhD".into(),
        organization: Some("Feiye + Co".into()),
        unit: None,
        email: Some("ada@example.com".into()),
        country: Some("gb".into()),
        bits,
        years: 5,
    }
}

/// Files made by OpenSSL: current defaults, 3DES, RC2-40 certificates, no password.
#[test]
fn opens_key_files_from_other_software() {
    for (file, password, name) in [
        ("rsa-modern.p12", "tëst1", "Rita RSA"),
        ("rsa-3des.p12", "test1", "Rita RSA"),
        ("rsa-rc2.p12", "test1", "Rita RSA"),
        ("ec.p12", "test1", "Eva Elliptic"),
        ("p384-nopass.p12", "", "Pia P384"),
    ] {
        let id = FileIdentity::load(&data(file), password).unwrap_or_else(|e| panic!("{file}: {e}"));
        let i = id.identity(&data(file));
        assert_eq!((i.name.as_str(), i.issuer.as_str(), i.expired), (name, "Song Test Root", false));
        assert!(i.email.ends_with("@example.com"));
        assert!(!id.sign_digest(&[7; 32]).unwrap().is_empty());
        assert_eq!(FileIdentity::load(&data(file), "wrong").unwrap_err().code(), "bad_password");
    }
}

#[test]
fn created_identities_reopen_only_with_their_password() {
    for (bits, file) in [(2048, "created-rsa.p12"), (256, "created-ec.p12")] {
        let p12 = create(&new(bits), "sécret pass").unwrap();
        dump(file, &p12);
        let i = FileIdentity::read(&p12, "sécret pass").unwrap().identity(Path::new("x.p12"));
        assert_eq!((i.name.as_str(), i.issuer.as_str(), i.email.as_str()), ("Ada Lövelace, PhD", "Ada Lövelace, PhD", "ada@example.com"));
        assert_eq!(FileIdentity::read(&p12, "secret pass").unwrap_err().code(), "bad_password");
    }
}

#[test]
fn bad_input_is_explained_not_accepted() {
    for f in [
        NewIdentity { name: " ".into(), ..new(256) },
        NewIdentity { country: Some("Norway".into()), ..new(256) },
        NewIdentity { email: Some("nobody".into()), ..new(256) },
        new(1024),
    ] {
        assert_eq!(create(&f, "long enough").unwrap_err().code(), "invalid");
    }
    assert!(create(&new(256), "123").is_err());
    let good = std::fs::read(data("ec.p12")).unwrap();
    for cut in [0, 1, 40, good.len() / 2, good.len() - 1] {
        assert!(FileIdentity::read(&good[..cut], "test1").is_err());
    }
}
