use std::string::String;

/// Errors produced while drawing operations into a bitmap.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The image bytes could not be decoded, or the image cannot be drawn
    /// within the size and memory limits.
    #[error("image: {0}")]
    Image(String),

    /// No usable font is loaded, or the font bytes could not be parsed.
    #[error("font: {0}")]
    Font(String),

    /// The payload cannot be encoded as the requested symbol.
    #[error("symbol: {0}")]
    Symbol(String),

    /// The page is taller than a bitmap can hold.
    #[error("the page is taller than 65535 dots")]
    PageTooLarge,

    /// The PNG encoder failed.
    #[error("png: {0}")]
    Png(String),
}
