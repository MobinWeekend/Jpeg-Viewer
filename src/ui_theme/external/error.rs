use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum ThemeError {
    #[error("could not read theme file '{path}': {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("theme file '{path}' is not valid UTF-8: {source}")]
    Utf8 {
        path: PathBuf,
        #[source]
        source: std::string::FromUtf8Error,
    },
    #[error("invalid TOML in theme '{origin}': {message}")]
    Parse { origin: String, message: String },
    #[error("invalid theme '{origin}' at {location}: {message}")]
    Validation {
        origin: String,
        location: String,
        message: String,
    },
    #[error("invalid or unsafe asset '{asset}' in theme '{origin}': {message}")]
    Asset {
        origin: String,
        asset: String,
        message: String,
    },
    #[error("theme '{0}' was not found")]
    NotFound(String),
    #[error("theme '{id}' does not provide the required {variant} appearance")]
    MissingVariant { id: String, variant: String },
    #[error("theme ID '{id}' is already registered from '{existing}'")]
    DuplicateId { id: String, existing: String },
}

impl ThemeError {
    pub(crate) fn validation(
        origin: impl Into<String>,
        location: impl AsRef<str>,
        message: impl Into<String>,
    ) -> Self {
        Self::Validation {
            origin: origin.into(),
            location: location.as_ref().to_owned(),
            message: message.into(),
        }
    }
}
