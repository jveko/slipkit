//! Core of slipkit: the receipt document model and printer profiles.
//!
//! This crate is `no_std` + `alloc`. It performs no I/O; everything is a pure
//! function from data to data, so it runs anywhere from servers to WASM to
//! microcontrollers.
#![no_std]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod error;
pub mod model;
pub mod profile;

pub use error::Error;
pub use model::{Document, Node, SCHEMA_VERSION};
pub use profile::Profile;
