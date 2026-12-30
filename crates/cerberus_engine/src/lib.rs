//! This is the Cerberus engine: passwords, certificates and signatures.

mod appearance;
mod asn1;
mod changes;
mod cms;
mod envelope;
mod fields;
pub mod identity;
mod keys;
mod lasting;
pub mod people;
mod pkcs12;
pub mod protect;
mod sign;
mod timestamp;
pub mod trust;
mod verify;
#[cfg(windows)]
pub mod windows;

pub use appearance::Appearance;
pub use envelope::Wrapping;
pub use lasting::preserve;
pub use sign::{clear, sign, Options, timestamp as timestamp_document};
pub use verify::{list, Signature, Status, TimeSource};

pub(crate) fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    getrandom::fill(&mut b).expect("the operating system's random number generator failed");
    b
}
