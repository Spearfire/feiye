use serde::ser::{Serialize, SerializeStruct, Serializer};

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("This document is protected. Enter its password to open it.")]
    PasswordRequired,
    #[error("This document is locked to certain people. Enter the password of the certificate \"{0}\" to open it.")]
    CertificatePassword(String),
    #[error("That password is not correct.")]
    BadPassword,
    #[error("The document's security settings do not allow this: {0}")]
    NotPermitted(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Unsupported(String),
    #[error("PDF error: {0}")]
    Pdf(String),
    #[error("Printing failed: {0}")]
    Print(String),
    #[error("Signature error: {0}")]
    Signature(String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Changed(String),
    #[error("Cancelled")]
    Cancelled,
    #[error("Lockdown is on, so Feiye stays off the internet. You can turn it off in Settings.")]
    Lockdown,
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Error::PasswordRequired => "password_required",
            Error::CertificatePassword(_) => "certificate_password",
            Error::BadPassword => "bad_password",
            Error::NotPermitted(_) => "not_permitted",
            Error::NotFound(_) => "not_found",
            Error::Invalid(_) => "invalid",
            Error::Unsupported(_) => "unsupported",
            Error::Pdf(_) => "pdf",
            Error::Print(_) => "print",
            Error::Signature(_) => "signature",
            Error::Io(_) => "io",
            Error::Changed(_) => "changed",
            Error::Cancelled => "cancelled",
            Error::Lockdown => "lockdown",
        }
    }
    pub fn pdf(e: impl std::fmt::Display) -> Self {
        Error::Pdf(e.to_string())
    }
    pub fn invalid(e: impl std::fmt::Display) -> Self {
        Error::Invalid(e.to_string())
    }
}

impl Serialize for Error {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        let mut st = s.serialize_struct("Error", 2)?;
        st.serialize_field("code", self.code())?;
        st.serialize_field("message", &self.to_string())?;
        st.end()
    }
}
