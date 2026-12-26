//! Password protection and digital signatures.

mod appearance;
mod asn1;
mod changes;
mod cms;
mod fields;
pub mod identity;
mod keys;
mod pkcs12;
pub mod protect;
mod sign;
mod timestamp;
pub mod trust;
mod verify;
#[cfg(windows)]
pub mod windows;

pub use appearance::Appearance;
pub use cms::Format;
pub use sign::{clear, sign, Options, timestamp as timestamp_document};
pub use verify::{list, Signature, Status, TimeSource};

/// Bytes from the operating system's generator.
pub(crate) fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    // There is no safe way to carry on without randomness.
    getrandom::fill(&mut b).expect("the operating system's random number generator failed");
    b
}
