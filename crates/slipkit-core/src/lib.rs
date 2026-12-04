//! Core of slipkit: the receipt document model, printer profiles and the
//! printer command languages.
//!
//! This crate is `no_std` + `alloc`. It performs no I/O; everything is a pure
//! function from data to data, so it runs anywhere from servers to WASM to
//! microcontrollers.
#![no_std]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod codepage;
mod error;
pub mod layout;
mod lower;
pub mod model;
pub mod profile;
pub mod protocol;
mod qr;

pub use error::Error;
pub use lower::{RenderMode, encode, to_ops};
pub use model::{Document, Node, SCHEMA_VERSION};
pub use profile::Profile;
