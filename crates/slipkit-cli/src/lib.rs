//! The slipkit command line and its virtual printer.
//!
//! The binary `slipkit` turns a document into printer bytes, draws a document
//! as a PNG, and runs a virtual printer that draws each job it receives. The
//! emulator lives in [`emu`] so tests and other tools can run it in process.

pub mod emu;
