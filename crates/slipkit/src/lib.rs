//! slipkit: one API for receipt printers, any brand, any language.
//!
//! Describe a receipt as a [`Document`], pick a printer [`Profile`], and
//! slipkit decides how each part prints on that printer.
//!
//! # Examples
//!
//! Parse a document:
//!
//! ```
//! let document = slipkit::Document::from_json(r#"{
//!     "schema": 1,
//!     "root": { "type": "column", "children": [
//!         { "type": "text", "content": "Hello" },
//!         { "type": "cut" }
//!     ]}
//! }"#)?;
//! assert_eq!(document.schema, slipkit::SCHEMA_VERSION);
//! # Ok::<(), slipkit::Error>(())
//! ```
//!
//! Encode it for a printer:
//!
//! ```
//! let document = slipkit::Document::from_json(r#"{
//!     "schema": 1,
//!     "root": { "type": "text", "content": "Hello" }
//! }"#)?;
//! # #[cfg(feature = "builtin-profiles")]
//! # {
//! let profile = slipkit::profile::by_id("TM-T88V")?;
//! let bytes = slipkit::encode(&document, &profile, slipkit::RenderMode::Auto)?;
//! assert!(bytes.starts_with(b"\x1B@"));
//! # }
//! # Ok::<(), slipkit::Error>(())
//! ```

pub use slipkit_core::{
    Document, Error, Node, Profile, RenderMode, SCHEMA_VERSION, encode, model, profile,
};
