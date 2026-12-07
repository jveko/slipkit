use alloc::string::String;
use alloc::vec::Vec;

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

    /// The input parsed but breaks a rule of the format that would make
    /// printing fail: a document rule, a profile rule or an option rule.
    #[error("{path}: {reason}")]
    Invalid {
        /// Location of the offending value, e.g. `root.children[2].style.size`.
        path: String,
        /// What is wrong with it.
        reason: String,
    },

    /// The output could not be turned into a page, for example because the page
    /// is too tall or a font is unavailable.
    #[error("{}", render_message(path, reason))]
    Render {
        /// Location of the offending node, when the error names one.
        path: Option<String>,
        /// What went wrong.
        reason: String,
    },

    /// The printer cannot print something, or the requested combination is
    /// not implemented.
    #[error("{}", unsupported_message(path, reason))]
    Unsupported {
        /// Location of the offending node, when the error names one.
        path: Option<String>,
        /// What cannot be printed or is not implemented.
        reason: String,
    },

    /// No profile with this id exists.
    #[error("unknown printer profile `{0}`")]
    UnknownProfile(String),

    /// A model name matches more than one bundled profile.
    #[error("{}", ambiguous_message(.model, .candidates))]
    AmbiguousProfile {
        /// The model string as the caller wrote it.
        model: String,
        /// Profile ids it matches, in bundled order.
        candidates: Vec<String>,
    },
}

/// Formats an unsupported error, placing the node path before the kind.
fn unsupported_message(path: &Option<String>, reason: &str) -> String {
    match path {
        Some(path) => alloc::format!("{path}: unsupported: {reason}"),
        None => alloc::format!("unsupported: {reason}"),
    }
}

/// Formats an ambiguous-profile error, listing every matching id.
fn ambiguous_message(model: &str, candidates: &[String]) -> String {
    alloc::format!(
        "printer model `{model}` matches several profiles: {}",
        candidates.join(", ")
    )
}

/// Formats a render error, placing the node path before the kind.
fn render_message(path: &Option<String>, reason: &str) -> String {
    match path {
        Some(path) => alloc::format!("{path}: cannot render: {reason}"),
        None => alloc::format!("cannot render: {reason}"),
    }
}

impl Error {
    /// Returns the location an error points at, if it has one.
    ///
    /// A document path looks like `root.children[2]`, naming the node an error
    /// is about. A profile path names the value, such as `media.dpi` or
    /// `media.width_dots`, and an option path looks like
    /// `options.drawer_on_ms`. Errors about the document as a whole or an
    /// operation with no node carry no path.
    pub fn path(&self) -> Option<&str> {
        match self {
            Self::Invalid { path, .. } => Some(path),
            Self::Render { path, .. } | Self::Unsupported { path, .. } => path.as_deref(),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Error;
    use alloc::string::{String, ToString};

    #[test]
    fn display_puts_the_path_before_the_kind() {
        let error = Error::Unsupported {
            path: Some(String::from("root.children[1]")),
            reason: String::from("a text line is wider than its box"),
        };
        assert_eq!(
            error.to_string(),
            "root.children[1]: unsupported: a text line is wider than its box"
        );
        let error = Error::Unsupported {
            path: None,
            reason: String::from("no raster graphics on x"),
        };
        assert_eq!(error.to_string(), "unsupported: no raster graphics on x");
        let error = Error::Render {
            path: Some(String::from("root.children[2]")),
            reason: String::from("the page is too tall to draw"),
        };
        assert_eq!(
            error.to_string(),
            "root.children[2]: cannot render: the page is too tall to draw"
        );
        let error = Error::Render {
            path: None,
            reason: String::from("no font is loaded"),
        };
        assert_eq!(error.to_string(), "cannot render: no font is loaded");
    }

    #[test]
    fn the_path_accessor_reads_each_variant() {
        assert_eq!(
            Error::Invalid {
                path: String::from("root.content"),
                reason: String::from("x")
            }
            .path(),
            Some("root.content")
        );
        assert_eq!(
            Error::Unsupported {
                path: Some(String::from("root")),
                reason: String::from("x")
            }
            .path(),
            Some("root")
        );
        assert_eq!(
            Error::Unsupported {
                path: None,
                reason: String::from("x")
            }
            .path(),
            None
        );
        assert_eq!(
            Error::Render {
                path: Some(String::from("root")),
                reason: String::from("x")
            }
            .path(),
            Some("root")
        );
        assert_eq!(Error::UnknownProfile(String::from("x")).path(), None);
    }
}
