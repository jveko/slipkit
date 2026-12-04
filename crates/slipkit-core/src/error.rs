use alloc::string::String;

/// Errors produced while reading documents, looking up printer profiles, and
/// producing printer output.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The input is not valid JSON, or does not match the document format.
    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),

    /// The document declares a schema version this crate cannot read.
    #[error(
        "unsupported document schema {found}; this version of slipkit supports schema {supported}"
    )]
    Schema {
        /// Version declared by the document.
        found: u32,
        /// Version this crate reads and writes.
        supported: u32,
    },

    /// The document parsed but breaks a rule of the format.
    #[error("{path}: {reason}")]
    Invalid {
        /// Location of the offending value, e.g. `root.children[2].style.size`.
        path: String,
        /// What is wrong with it.
        reason: String,
    },

    /// The output could not be turned into a page, for example because the page is
    /// too tall or a font is unavailable.
    #[error("cannot render: {0}")]
    Render(String),

    /// The printer cannot print something, or the requested combination is
    /// not implemented.
    #[error("unsupported: {0}")]
    Unsupported(String),

    /// No profile with this id exists.
    #[error("unknown printer profile `{0}`")]
    UnknownProfile(String),
}
