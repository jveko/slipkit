//! The C ABI of slipkit for other languages.
//!
//! This crate exposes the slipkit facade behind a C surface: the ABI version,
//! [`slipkit_preview`], [`slipkit_encode`], [`slipkit_print_tcp`],
//! [`slipkit_profiles`], three accessors and [`slipkit_result_free`]. The
//! header `include/slipkit.h` declares the same items for a C caller. Every
//! input is UTF-8 bytes plus a length, nothing is NUL-terminated, and no input
//! pointer is retained after the call.
//!
//! # Results and ownership
//!
//! A call returns an owned [`SlipkitResult`], never null. The result carries
//! either its outputs or an error, never both. The accessors borrow the
//! buffers, and their pointers stay valid until [`slipkit_result_free`]. The
//! caller copies out what it needs and frees the result exactly once. A null
//! pointer is accepted by the accessors and by the free.
//!
//! An empty output is reported as absent: the accessor writes a length of 0
//! and returns a null pointer. A null `len` makes an accessor return null
//! without writing.
//!
//! # Errors
//!
//! A failed call carries an error body as JSON. `kind` is a stable snake_case
//! string and the field to match on. `message` is human-readable text that is
//! not stable. `path` names the offending node or value when the facade names
//! one. A null pointer with a length, a length above `isize::MAX`, and bytes
//! that are not UTF-8 are reported as `invalid_input` naming the argument.
//!
//! Every error from [`slipkit_print_tcp`] also carries `printed`: `"nothing"`
//! when no byte of the job can have reached the printer, and `"maybe"` when a
//! retry may duplicate a receipt. Errors from the other functions never carry
//! it.
//!
//! # Panics
//!
//! A panic inside the library is caught and reported as an `internal` error,
//! so it never aborts the host process. The crate therefore needs the default
//! `panic = "unwind"` strategy and refuses a `panic = "abort"` build.
//!
//! # Threads
//!
//! Calls are independent. No function keeps a lock while it works, so calls on
//! different threads run in parallel. Every call blocks its thread. There is
//! no callback into the caller and no cancellation.

#[cfg(panic = "abort")]
compile_error!("slipkit-ffi needs panic = unwind so a panic becomes an error instead of aborting");

mod abi;

pub use abi::{
    SlipkitResult, slipkit_abi_version, slipkit_encode, slipkit_preview, slipkit_print_tcp,
    slipkit_profiles, slipkit_result_bytes, slipkit_result_error, slipkit_result_free,
    slipkit_result_json,
};

/// The version of the C surface this crate implements.
///
/// [`slipkit_abi_version`] returns it, and the header defines the same number
/// as `SLIPKIT_ABI_VERSION`. A caller compares the two and refuses a library
/// whose number differs.
pub const ABI_VERSION: u32 = 1;
