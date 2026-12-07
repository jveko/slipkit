//! Core of slipkit: the receipt document model, printer profiles and the
//! printer command languages.
//!
//! A dot is the smallest mark the printer can make. Its size comes from the
//! printer's resolution, [`Profile::dpi`]. Sizes and positions in this crate are
//! in dots unless a type says otherwise.
//!
//! This crate is `no_std` + `alloc`. It performs no I/O. Everything is a pure
//! function from data to data, so it runs anywhere from servers to WASM to
//! microcontrollers.
#![no_std]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod barcode;
mod codepage;
mod error;
mod image;
pub mod layout;
mod lower;
pub mod model;
pub mod profile;
pub mod protocol;
mod qr;
pub mod raster;
mod report;
mod text;
pub mod ui;

pub use error::Error;
pub use lower::{Lowered, Options, RenderMode, encode, lower, to_ops, to_ops_with};
pub use model::{Document, MAX_DEPTH, Node, SCHEMA_VERSION};
pub use profile::Profile;
pub use raster::{BandImage, BandPart, RasterError, Rasterize, TextMode};
pub use report::{RasterBand, RawCommand, Report, Substitution, SubstitutionKind};
