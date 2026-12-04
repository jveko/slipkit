//! Bitmap drawing and print preview for slipkit.
//!
//! This crate draws print operations into a dot bitmap and provides the
//! primitives for raster text, codes and images. A dot is the smallest mark
//! the printer can make, and every size and position here is in dots.
//!
//! The crate is `std` only. It performs no I/O and keeps its font, image and
//! barcode dependencies private, so the public API uses only slipkit types.

mod error;

pub use error::Error;
