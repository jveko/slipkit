#![allow(unsafe_code)] // The C boundary needs raw pointers; every block has a SAFETY comment.

//! The C boundary. Every raw pointer and unsafe block of the crate lives here.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use serde::Serialize;
use slipkit::profile;
use slipkit::{
    Document, Encoder, Error, Operation, Options, PrintError, Printer, Profile, TransportError,
};

/// The error body written when a call panics.
///
/// It is a fixed byte string, so the panic path does not run the serializer.
const PANIC_BODY: &[u8] = br#"{"kind":"internal","message":"the native library panicked"}"#;

/// The error body written when a print panics.
///
/// A panic during a print may happen after bytes were sent, so this body says
/// a retry may duplicate a receipt. It is fixed for the same reason as
/// [`PANIC_BODY`].
const PRINT_PANIC_BODY: &[u8] =
    br#"{"kind":"internal","message":"the native library panicked","printed":"maybe"}"#;

/// The owned result of one call.
///
/// It carries either its outputs or an error, never both. Read it through
/// [`slipkit_result_bytes`], [`slipkit_result_json`] and
/// [`slipkit_result_error`], then free it once with [`slipkit_result_free`].
pub struct SlipkitResult {
    bytes: Vec<u8>,
    json: Vec<u8>,
    error: Vec<u8>,
}

/// One error body, in the shape the accessors report it.
struct Failure {
    kind: &'static str,
    message: String,
    path: Option<String>,
    printed: Option<&'static str>,
}

impl Failure {
    /// Serializes the body. The shape is fixed, so a failure here is a defect.
    fn to_json(&self) -> Vec<u8> {
        #[derive(Serialize)]
        struct Body<'a> {
            kind: &'a str,
            message: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            path: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            printed: Option<&'a str>,
        }
        serde_json::to_vec(&Body {
            kind: self.kind,
            message: &self.message,
            path: self.path.as_deref(),
            printed: self.printed,
        })
        .expect("an error body is a fixed JSON shape")
    }
}

/// The output buffers of a successful call, or the error body of a failed one.
type Reply = Result<(Vec<u8>, Vec<u8>), Failure>;

/// Builds an error body with no path.
fn failure(kind: &'static str, message: impl Into<String>) -> Failure {
    Failure {
        kind,
        message: message.into(),
        path: None,
        printed: None,
    }
}

/// Builds the `invalid_input` body for one argument.
fn invalid_input(name: &str, reason: &str) -> Failure {
    failure("invalid_input", format!("the {name} argument {reason}"))
}

/// One entry in the array [`slipkit_profiles`] returns.
///
/// The fields are borrowed from the bundled profiles, which live for the whole
/// program. `aliases` is always present, even when it is empty.
#[derive(Serialize)]
struct ProfileSummary<'a> {
    id: &'a str,
    name: &'a str,
    vendor: &'a str,
    protocol: profile::Protocol,
    aliases: &'a [String],
}

/// Maps a facade error to its error body.
fn facade_error(error: &Error) -> Failure {
    match error {
        Error::Invalid { path, reason } => Failure {
            kind: "invalid_value",
            message: reason.clone(),
            path: Some(path.clone()),
            printed: None,
        },
        Error::Render { path, reason } => Failure {
            kind: "render",
            message: reason.clone(),
            path: path.clone(),
            printed: None,
        },
        Error::Unsupported { path, reason } => Failure {
            kind: "unsupported",
            message: reason.clone(),
            path: path.clone(),
            printed: None,
        },
        Error::Json(_) => failure("invalid_json", error.to_string()),
        Error::Schema { .. } => failure("schema", error.to_string()),
        Error::UnknownProfile(_) => failure("unknown_profile", error.to_string()),
        Error::AmbiguousProfile { .. } => failure("ambiguous_profile", error.to_string()),
        _ => failure("internal", error.to_string()),
    }
}

/// How much of a job may have reached the printer when a transport step fails.
///
/// The answer is `"nothing"` only when no byte of the job can have been sent:
/// an address that cannot be read, a connection that never opened, or a
/// timeout while opening. Every other step can leave a partial or complete
/// receipt on the device, or is outside the documented retry table, so it
/// answers `"maybe"`.
fn printed_of(error: &TransportError) -> &'static str {
    match error {
        TransportError::Address { .. } | TransportError::Connect { .. } => "nothing",
        TransportError::Timeout {
            operation: Operation::Open,
            ..
        } => "nothing",
        _ => "maybe",
    }
}

/// Maps a transport error to its error body with what may have printed.
fn transport_error(error: &TransportError) -> Failure {
    Failure {
        kind: "transport",
        message: error.to_string(),
        path: None,
        printed: Some(printed_of(error)),
    }
}

/// Maps a print failure to its error body with what may have printed.
///
/// An encode error sends no bytes, so it answers `"nothing"`. A print failure
/// this ABI does not name answers `"maybe"`: the step it failed at is unknown,
/// and a retry may duplicate a receipt.
fn print_error(error: &PrintError) -> Failure {
    match error {
        PrintError::Encode(error) => facade_error(error),
        PrintError::Transport(error) => transport_error(error),
        _ => Failure {
            kind: "internal",
            message: error.to_string(),
            path: None,
            printed: Some("maybe"),
        },
    }
}

/// The outcome of one export body after the panic guard.
type Caught = std::thread::Result<Result<(Vec<u8>, Vec<u8>), Vec<u8>>>;

/// Turns a caught reply into an owned result and returns the pointer.
///
/// A panic becomes `panic_body`, which the caller picks for its kind of call.
/// This is the only place that allocates a result.
fn into_result(reply: Caught, panic_body: &'static [u8]) -> *mut SlipkitResult {
    let (bytes, json, error) = match reply {
        Ok(Ok((bytes, json))) => (bytes, json, Vec::new()),
        Ok(Err(error)) => (Vec::new(), Vec::new(), error),
        Err(payload) => {
            // A payload whose `Drop` panics must not escape the guard.
            std::mem::forget(payload);
            (Vec::new(), Vec::new(), panic_body.to_vec())
        }
    };
    Box::into_raw(Box::new(SlipkitResult { bytes, json, error }))
}

/// Runs one export body, turns its reply into an owned result, and returns the pointer.
///
/// A panic becomes the fixed [`PANIC_BODY`].
fn finish(body: impl FnOnce() -> Reply) -> *mut SlipkitResult {
    let reply = catch_unwind(AssertUnwindSafe(|| {
        body().map_err(|failure| failure.to_json())
    }));
    into_result(reply, PANIC_BODY)
}

/// Runs one print body, turns its reply into an owned result, and returns the pointer.
///
/// Every failure carries `printed`. A failure that names no value gets
/// `"nothing"`, because only an input, JSON, profile, options or encode error
/// reaches this point without one, and every one of those sends no bytes. A
/// panic becomes the fixed [`PRINT_PANIC_BODY`].
fn finish_print(body: impl FnOnce() -> Reply) -> *mut SlipkitResult {
    let reply = catch_unwind(AssertUnwindSafe(|| {
        body().map_err(|failure| {
            let failure = match failure.printed {
                Some(_) => failure,
                None => Failure {
                    printed: Some("nothing"),
                    ..failure
                },
            };
            failure.to_json()
        })
    }));
    into_result(reply, PRINT_PANIC_BODY)
}

/// Reads one input argument as UTF-8.
///
/// A zero length is the empty string whatever the pointer. A null pointer with
/// a length, a length above `isize::MAX`, and bytes that are not UTF-8 are
/// `invalid_input`.
///
/// # Safety
///
/// `pointer` must be null or point to `len` readable bytes that stay valid for
/// the returned borrow.
unsafe fn text<'a>(pointer: *const u8, len: usize, name: &str) -> Result<&'a str, Failure> {
    if len == 0 {
        return Ok("");
    }
    if len > isize::MAX as usize {
        return Err(invalid_input(name, "is longer than isize::MAX"));
    }
    if pointer.is_null() {
        return Err(invalid_input(name, "is null with a non-zero length"));
    }
    // SAFETY: `pointer` is non-null and points to `len` readable bytes.
    let bytes = unsafe { std::slice::from_raw_parts(pointer, len) };
    std::str::from_utf8(bytes).map_err(|_| invalid_input(name, "is not valid UTF-8"))
}

/// Reads an optional input argument as UTF-8.
///
/// A zero length means the argument is absent, whatever the pointer. A
/// non-empty argument follows the rules of [`text`].
///
/// # Safety
///
/// `pointer` must be null or point to `len` readable bytes that stay valid for
/// the returned borrow.
unsafe fn optional_text<'a>(
    pointer: *const u8,
    len: usize,
    name: &str,
) -> Result<Option<&'a str>, Failure> {
    if len == 0 {
        return Ok(None);
    }
    // SAFETY: the caller upholds the pointer contract of `text`.
    unsafe { text(pointer, len, name) }.map(Some)
}

/// Resolves a profile name or a profile object to a profile.
fn resolve_profile(text: &str) -> Result<Profile, Failure> {
    if text.trim_start().starts_with('{') {
        return Profile::from_json(text).map_err(|error| facade_error(&error));
    }
    profile::find(text).map_err(|error| facade_error(&error))
}

/// Parses the options argument, where an absent argument means the defaults.
fn parse_options(text: Option<&str>) -> Result<Options, Failure> {
    match text {
        Some(text) => Options::from_json(text).map_err(|error| facade_error(&error)),
        None => Ok(Options::default()),
    }
}

/// Writes an output buffer's length and returns its pointer, or null when absent.
///
/// A null result or a null `len` returns null; a null `len` writes nothing.
///
/// # Safety
///
/// `result` must be null or come from an export and must not have been freed.
/// `len` must be null or point to a writable `usize`.
unsafe fn output(
    result: *const SlipkitResult,
    len: *mut usize,
    which: fn(&SlipkitResult) -> &[u8],
) -> *const u8 {
    if len.is_null() {
        return ptr::null();
    }
    // SAFETY: `result` is null or a live result from an export.
    let Some(result) = (unsafe { result.as_ref() }) else {
        // SAFETY: `len` is non-null and points to a writable `usize`.
        unsafe { len.write(0) };
        return ptr::null();
    };
    let buffer = which(result);
    // SAFETY: `len` is non-null and points to a writable `usize`.
    unsafe { len.write(buffer.len()) };
    if buffer.is_empty() {
        ptr::null()
    } else {
        buffer.as_ptr()
    }
}

/// Returns the version of the C surface this library implements.
#[unsafe(no_mangle)]
pub extern "C" fn slipkit_abi_version() -> u32 {
    crate::ABI_VERSION
}

/// Builds the profile array reply.
///
/// A failure to parse the embedded bundle is a build defect, so it is reported
/// as `internal` rather than as malformed caller input.
fn profiles_reply(builtin: Result<&[Profile], Error>) -> Reply {
    let profiles = builtin.map_err(|error| failure("internal", error.to_string()))?;
    let summaries: Vec<ProfileSummary> = profiles
        .iter()
        .map(|profile| ProfileSummary {
            id: &profile.id,
            name: &profile.name,
            vendor: &profile.vendor,
            protocol: profile.protocol,
            aliases: &profile.aliases,
        })
        .collect();
    let json = serde_json::to_vec(&summaries).expect("a profile summary serializes to JSON");
    Ok((Vec::new(), json))
}

/// Returns every bundled printer profile as a JSON array.
///
/// The array is in bundled order and every entry carries `id`, `name`,
/// `vendor`, `protocol` and `aliases`. The embedded data is parsed on first
/// use; a parse failure is a build defect and is reported as `internal`.
///
/// # Errors
///
/// The result carries an `internal` error when the embedded profile data does
/// not parse or the library panics. No caller input can fail this call.
#[unsafe(no_mangle)]
pub extern "C" fn slipkit_profiles() -> *mut SlipkitResult {
    finish(|| profiles_reply(profile::builtin()))
}

/// Draws a document as a PNG preview.
///
/// The document is UTF-8 JSON. The profile is a bundled profile name or a
/// profile object. An absent options argument means the default options.
///
/// # Errors
///
/// The result carries an error instead of a PNG. Its `kind` is one of:
/// `invalid_input` for a null pointer with a length, a length above
/// `isize::MAX`, or bytes that are not UTF-8; `invalid_json` when the document
/// does not parse; `schema` when the document declares another schema version;
/// `invalid_value` when a document, profile or option value breaks a rule;
/// `render` when the document cannot be drawn, for example because the page is
/// too tall; `unsupported` when the profile cannot print something;
/// `unknown_profile` when the profile name matches nothing;
/// `ambiguous_profile` when it matches several profiles; and `internal` when
/// the library panics.
///
/// # Safety
///
/// Each pointer must be null or point to its length in readable bytes for the
/// call. A null pointer with a non-zero length is rejected.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn slipkit_preview(
    document_json: *const u8,
    document_len: usize,
    profile: *const u8,
    profile_len: usize,
    options_json: *const u8,
    options_len: usize,
) -> *mut SlipkitResult {
    finish(|| {
        // SAFETY: the caller upholds the pointer contract of every argument.
        let document_text = unsafe { text(document_json, document_len, "document") }?;
        let document = Document::from_json(document_text).map_err(|error| facade_error(&error))?;
        // SAFETY: the caller upholds the pointer contract of every argument.
        let profile_text = unsafe { text(profile, profile_len, "profile") }?;
        let profile = resolve_profile(profile_text)?;
        // SAFETY: the caller upholds the pointer contract of every argument.
        let options_text = unsafe { optional_text(options_json, options_len, "options") }?;
        let options = parse_options(options_text)?;
        let png = Encoder::new(&profile)
            .options(options)
            .preview(&document)
            .map_err(|error| facade_error(&error))?;
        Ok((png, Vec::new()))
    })
}

/// Encodes a document as printer bytes and returns the report as JSON.
///
/// The document is UTF-8 JSON. The profile is a bundled profile name or a
/// profile object. An absent options argument means the default options.
///
/// # Errors
///
/// The result carries an error instead of printer bytes and a report. Its
/// `kind` is one of: `invalid_input` for a null pointer with a length, a
/// length above `isize::MAX`, or bytes that are not UTF-8; `invalid_json` when
/// the document does not parse; `schema` when the document declares another
/// schema version; `invalid_value` when a document, profile or option value
/// breaks a rule; `render` when the document cannot be drawn, for example
/// because the page is too tall; `unsupported` when the profile cannot print
/// something; `unknown_profile` when the profile name matches nothing;
/// `ambiguous_profile` when it matches several profiles; and `internal` when
/// the library panics.
///
/// # Safety
///
/// Each pointer must be null or point to its length in readable bytes for the
/// call. A null pointer with a non-zero length is rejected.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn slipkit_encode(
    document_json: *const u8,
    document_len: usize,
    profile: *const u8,
    profile_len: usize,
    options_json: *const u8,
    options_len: usize,
) -> *mut SlipkitResult {
    finish(|| {
        // SAFETY: the caller upholds the pointer contract of every argument.
        let document_text = unsafe { text(document_json, document_len, "document") }?;
        let document = Document::from_json(document_text).map_err(|error| facade_error(&error))?;
        // SAFETY: the caller upholds the pointer contract of every argument.
        let profile_text = unsafe { text(profile, profile_len, "profile") }?;
        let profile = resolve_profile(profile_text)?;
        // SAFETY: the caller upholds the pointer contract of every argument.
        let options_text = unsafe { optional_text(options_json, options_len, "options") }?;
        let options = parse_options(options_text)?;
        let output = Encoder::new(&profile)
            .options(options)
            .encode(&document)
            .map_err(|error| facade_error(&error))?;
        let report = serde_json::to_vec(&output.report).expect("a report serializes to JSON");
        Ok((output.bytes, report))
    })
}

/// Prints a document over TCP and returns the report as JSON.
///
/// The address is a printer host and port, for example `192.168.1.50:9100`.
/// The document is UTF-8 JSON. The profile is a bundled profile name or a
/// profile object. An absent options argument means the default options. The
/// document is encoded before the connection opens, so a document that cannot
/// be encoded sends nothing.
///
/// # Errors
///
/// The result carries an error instead of a report. Its `kind` is one of:
/// `invalid_input` for a null pointer with a length, a length above
/// `isize::MAX`, or bytes that are not UTF-8; `invalid_json` when the document
/// does not parse; `schema` when the document declares another schema version;
/// `invalid_value` when a document, profile or option value breaks a rule;
/// `render` when the document cannot be drawn, for example because the page is
/// too tall; `unsupported` when the profile cannot print something;
/// `unknown_profile` when the profile name matches nothing;
/// `ambiguous_profile` when it matches several profiles; `transport` when the
/// address cannot be read or the job cannot be carried to the device; and
/// `internal` when the library panics or a print failure has no name here.
///
/// Every error from this call carries `printed`. It is `"nothing"` when no
/// byte of the job can have reached the printer: an input, JSON, profile,
/// options or encode error, an address that cannot be read, a connection that
/// never opened, or a timeout while opening. It is `"maybe"` when a retry may
/// duplicate a receipt: a write, a finish, a read, an unsupported transport
/// step, a transport error outside the retry table, or a caught panic.
///
/// # Safety
///
/// Each pointer must be null or point to its length in readable bytes for the
/// call. A null pointer with a non-zero length is rejected.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn slipkit_print_tcp(
    address: *const u8,
    address_len: usize,
    document_json: *const u8,
    document_len: usize,
    profile: *const u8,
    profile_len: usize,
    options_json: *const u8,
    options_len: usize,
) -> *mut SlipkitResult {
    finish_print(|| {
        // SAFETY: the caller upholds the pointer contract of every argument.
        let document_text = unsafe { text(document_json, document_len, "document") }?;
        let document = Document::from_json(document_text).map_err(|error| facade_error(&error))?;
        // SAFETY: the caller upholds the pointer contract of every argument.
        let profile_text = unsafe { text(profile, profile_len, "profile") }?;
        let profile = resolve_profile(profile_text)?;
        // SAFETY: the caller upholds the pointer contract of every argument.
        let options_text = unsafe { optional_text(options_json, options_len, "options") }?;
        let options = parse_options(options_text)?;
        // SAFETY: the caller upholds the pointer contract of every argument.
        let address = unsafe { text(address, address_len, "address") }?;
        let printer = Printer::tcp(address, profile).map_err(|error| transport_error(&error))?;
        let report = printer
            .options(options)
            .print(&document)
            .map_err(|error| print_error(&error))?;
        let report = serde_json::to_vec(&report).expect("a report serializes to JSON");
        Ok((Vec::new(), report))
    })
}

/// Writes the length of the PNG or printer bytes and returns their pointer, or null.
///
/// # Safety
///
/// `result` must be null or come from an export and must not have been freed.
/// `len` must be null or point to a writable `usize`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn slipkit_result_bytes(
    result: *const SlipkitResult,
    len: *mut usize,
) -> *const u8 {
    // SAFETY: the caller upholds the pointer contract.
    unsafe { output(result, len, |result| &result.bytes) }
}

/// Writes the length of the report JSON and returns its pointer, or null.
///
/// # Safety
///
/// `result` must be null or come from an export and must not have been freed.
/// `len` must be null or point to a writable `usize`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn slipkit_result_json(
    result: *const SlipkitResult,
    len: *mut usize,
) -> *const u8 {
    // SAFETY: the caller upholds the pointer contract.
    unsafe { output(result, len, |result| &result.json) }
}

/// Writes the length of the error JSON and returns its pointer, or null.
///
/// # Safety
///
/// `result` must be null or come from an export and must not have been freed.
/// `len` must be null or point to a writable `usize`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn slipkit_result_error(
    result: *const SlipkitResult,
    len: *mut usize,
) -> *const u8 {
    // SAFETY: the caller upholds the pointer contract.
    unsafe { output(result, len, |result| &result.error) }
}

/// Frees a result and its buffers. A null pointer does nothing.
///
/// # Safety
///
/// `result` must be null, or a pointer from a call that has not been freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn slipkit_result_free(result: *mut SlipkitResult) {
    if result.is_null() {
        return;
    }
    // SAFETY: `result` came from `Box::into_raw` in `finish` and is freed once here.
    drop(unsafe { Box::from_raw(result) });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panicking_body_returns_the_internal_error() {
        let result = finish(|| panic!("boom"));
        let mut error_len = 0;
        // SAFETY: the result is live and `error_len` points to a live local.
        let error_pointer = unsafe { slipkit_result_error(result, &mut error_len) };
        assert!(!error_pointer.is_null(), "a panic reports an error");
        // SAFETY: the accessor returned a pointer to `error_len` readable bytes that stay valid until the result is freed.
        let error: serde_json::Value =
            serde_json::from_slice(unsafe { std::slice::from_raw_parts(error_pointer, error_len) })
                .expect("the error is JSON");
        assert_eq!(error["kind"], "internal");
        assert_eq!(error["message"], "the native library panicked");
        assert!(
            error.get("printed").is_none(),
            "a non-print panic reports no printed field"
        );
        let mut bytes_len = 0;
        // SAFETY: the result is live and `bytes_len` points to a live local.
        let bytes_pointer = unsafe { slipkit_result_bytes(result, &mut bytes_len) };
        assert!(bytes_pointer.is_null(), "a panic returns no bytes");
        // SAFETY: the result is owned by this test and freed once.
        unsafe { slipkit_result_free(result) };
    }

    #[test]
    fn a_broken_bundle_is_reported_as_internal() {
        let error = Error::from(
            serde_json::from_str::<serde_json::Value>("").expect_err("empty text is not JSON"),
        );
        let message = error.to_string();
        let failure = match profiles_reply(Err(error)) {
            Ok(_) => panic!("a broken bundle must not produce a profile array"),
            Err(failure) => failure,
        };
        assert_eq!(failure.kind, "internal");
        assert_eq!(failure.message, message);
    }

    #[test]
    fn printed_follows_the_retry_table() {
        use std::io;
        use std::time::Duration;

        let address = "127.0.0.1:9100";
        let io_error = || io::Error::from(io::ErrorKind::TimedOut);
        let timeout = |operation| TransportError::Timeout {
            address: address.to_owned(),
            operation,
            after: Some(Duration::from_secs(1)),
        };
        let cases = [
            (
                TransportError::Address {
                    address: address.to_owned(),
                    reason: "no port".to_owned(),
                },
                "nothing",
            ),
            (
                TransportError::Connect {
                    address: address.to_owned(),
                    source: io_error(),
                },
                "nothing",
            ),
            (timeout(Operation::Open), "nothing"),
            (
                TransportError::Write {
                    address: address.to_owned(),
                    source: io_error(),
                },
                "maybe",
            ),
            (timeout(Operation::Write), "maybe"),
            (
                TransportError::Finish {
                    address: address.to_owned(),
                    source: io_error(),
                },
                "maybe",
            ),
            (timeout(Operation::Read), "maybe"),
            (
                TransportError::Read {
                    address: address.to_owned(),
                    source: io_error(),
                },
                "maybe",
            ),
            (
                TransportError::Unsupported {
                    operation: Operation::Open,
                },
                "maybe",
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(printed_of(&error), expected, "{error}");
        }
    }

    #[test]
    fn a_printing_panic_may_have_printed() {
        let result = finish_print(|| panic!("boom"));
        let mut error_len = 0;
        // SAFETY: the result is live and `error_len` points to a live local.
        let error_pointer = unsafe { slipkit_result_error(result, &mut error_len) };
        assert!(!error_pointer.is_null(), "a panic reports an error");
        // SAFETY: the accessor returned a pointer to `error_len` readable bytes that stay valid until the result is freed.
        let error: serde_json::Value =
            serde_json::from_slice(unsafe { std::slice::from_raw_parts(error_pointer, error_len) })
                .expect("the error is JSON");
        assert_eq!(error["kind"], "internal");
        assert_eq!(error["message"], "the native library panicked");
        assert_eq!(error["printed"], "maybe");
        // SAFETY: the result is owned by this test and freed once.
        unsafe { slipkit_result_free(result) };
    }

    #[test]
    fn a_caught_payload_is_forgotten() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static DROPS: AtomicUsize = AtomicUsize::new(0);

        struct Payload;

        impl Drop for Payload {
            fn drop(&mut self) {
                DROPS.fetch_add(1, Ordering::SeqCst);
            }
        }

        let result = finish(|| std::panic::panic_any(Payload));
        assert_eq!(
            DROPS.load(Ordering::SeqCst),
            0,
            "the caught payload is forgotten, not dropped inside the guard"
        );
        // SAFETY: the result is owned by this test and freed once.
        unsafe { slipkit_result_free(result) };
    }
}
