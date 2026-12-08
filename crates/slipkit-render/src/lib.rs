//! Bitmap drawing and print preview for slipkit.
//!
//! This crate draws print operations into a dot bitmap and provides the
//! primitives for raster text, codes and images. A dot is the smallest mark
//! the printer can make, and every size and position here is in dots.
//!
//! The crate is `std` only. It performs no I/O and keeps its font, image and
//! barcode dependencies private, so the public API uses only slipkit types.
//!
//! # Drawing bands
//!
//! [`Rasterizer`] implements the core rasterizer over a [`Painter`]. It draws
//! each band part at its own position: cell text, shaped text, images, QR
//! codes and barcodes. Images are resized to their part box before dithering.
//! A part it cannot draw is an error, never clipped ink. Output depends only
//! on the painter, the profile and the parts, and reads no clocks, the
//! environment or the file system.
//!
//! # Preview fidelity
//!
//! The page renderer produces a print, not a screenshot. It draws every
//! barcode symbol at its module width, draws Code 39 and ITF with a narrow
//! element of that width and the profile's wide element, and sets
//! human-readable barcode text in font A. Clear space around a symbol comes from layout
//! alone: a QR code keeps vertical clear space, and a code keeps horizontal
//! clear space beside a text, divider, image, QR code, barcode or container
//! sibling (a spacer or control sibling gives none), only while the document
//! fits with that space; the painter adds none to a symbol itself. A
//! cut becomes a dashed marker followed by eight dots of paper. Text pending
//! before a graphic prints on its own line, and raster images honor the
//! current alignment. A line feeds at least the tallest character height, so
//! taller characters keep their full height, and mixed sizes on one line
//! share a baseline. Text still pending when the operations end is dropped.
//! The default line advance is the profile's: one sixth of an inch on
//! ESC/POS and 4 mm on StarPRNT. `ESC z` and `ESC 0` draw at 3 mm or 4 mm, a
//! tear bar feed draws the cut marker, a drawer draws nothing, and a StarPRNT
//! raster band draws at the current position and advances one dot per row.
//!
//! Several foreign-stream limitations remain: a Code 128 stream that switches
//! sets with `{A` draws the switch as literal set B data; a foreign `{B`
//! payload of even digits draws in set C, so it is narrower than the printer's
//! set B; and an overlong text line is clipped at the page edge where a
//! printer wraps.

mod error;
mod geometry;
mod page;
mod painter;
mod rasterizer;

pub use error::Error;
pub use geometry::{Point, Rect, ShapedInk, Size, TextOptions, fill_rect};
pub use page::{render, render_png, render_png_with, render_with};
pub use painter::{BarcodeSpec, Painter};
pub use rasterizer::Rasterizer;
