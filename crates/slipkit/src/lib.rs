//! slipkit: one API for receipt printers, any brand, any language.
//!
//! Describe a receipt as a [`Document`], pick a printer [`Profile`], and
//! slipkit decides how each part prints on that printer.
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

pub use slipkit_core::{Document, Error, Node, Profile, SCHEMA_VERSION, model, profile};
