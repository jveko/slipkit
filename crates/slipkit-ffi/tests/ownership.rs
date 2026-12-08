//! A freed result leaves no memory behind.
//!
//! The test installs a counting allocator whose live-byte count belongs to the
//! calling thread, runs every call kind three times on one thread, and checks
//! that the count returns to its baseline once each result is read and freed.

#![allow(unsafe_code)] // The test calls the raw exports and installs the counting allocator.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use slipkit_ffi::{
    SlipkitResult, slipkit_encode, slipkit_preview, slipkit_print_tcp, slipkit_profiles,
    slipkit_result_bytes, slipkit_result_error, slipkit_result_free, slipkit_result_json,
};

thread_local! {
    static LIVE: Cell<isize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: every call is forwarded to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the layout is forwarded unchanged to the system allocator.
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            let _ = LIVE.try_with(|live| live.set(live.get() + layout.size() as isize));
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: the pointer and layout come from this allocator's alloc.
        unsafe { System.dealloc(pointer, layout) };
        let _ = LIVE.try_with(|live| live.set(live.get() - layout.size() as isize));
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The receipt document the calls draw and encode.
const FIXTURE: &str = include_str!("fixtures/receipt.json");

/// The bundled profile the calls name.
const PROFILE: &str = "TM-T88V";

/// A document of another schema, so the preview returns an error.
const OTHER_SCHEMA: &str = r#"{"schema":2,"root":{"type":"text","content":"x"}}"#;

/// The shape every result accessor has.
type Accessor = unsafe extern "C" fn(*const SlipkitResult, *mut usize) -> *const u8;

/// Returns the bytes the current thread has allocated and not freed.
fn live() -> isize {
    LIVE.with(Cell::get)
}

/// Copies one buffer out of a live result.
///
/// # Safety
///
/// `result` must come from an export and must not have been freed.
unsafe fn copy(result: *const SlipkitResult, accessor: Accessor) -> Vec<u8> {
    let mut len = 0;
    // SAFETY: the result is live and `len` points to a live local.
    let pointer = unsafe { accessor(result, &mut len) };
    if pointer.is_null() {
        assert_eq!(len, 0, "an absent buffer has length zero");
        return Vec::new();
    }
    // SAFETY: the accessor returned `len` readable bytes that stay valid until the result is freed.
    unsafe { std::slice::from_raw_parts(pointer, len) }.to_vec()
}

/// Reads a result's three buffers and frees the result.
///
/// The caller drops the copies before it compares the thread's live byte count.
///
/// # Safety
///
/// `result` must come from an export and must not have been freed.
unsafe fn take(result: *mut SlipkitResult) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    // SAFETY: the result is live.
    let bytes = unsafe { copy(result, slipkit_result_bytes) };
    // SAFETY: the result is live.
    let json = unsafe { copy(result, slipkit_result_json) };
    // SAFETY: the result is live.
    let error = unsafe { copy(result, slipkit_result_error) };
    // SAFETY: the result is live and is freed once here.
    unsafe { slipkit_result_free(result) };
    (bytes, json, error)
}

/// Draws `document` and checks that reading and freeing the result leaves no byte behind.
fn preview_leaves_nothing(document: &[u8], baseline: isize, pass: i32) {
    // SAFETY: the pointers cover the live document and profile slices, and the absent options are a null pointer with length zero.
    let result = unsafe {
        slipkit_preview(
            document.as_ptr(),
            document.len(),
            PROFILE.as_ptr(),
            PROFILE.len(),
            std::ptr::null(),
            0,
        )
    };
    assert!(!result.is_null(), "a call returns a result, never null");
    // SAFETY: the result is live.
    let (bytes, json, error) = unsafe { take(result) };
    assert!(!bytes.is_empty(), "the preview produced a PNG");
    assert!(json.is_empty(), "a preview carries no report");
    assert!(error.is_empty(), "a successful preview carries no error");
    drop((bytes, json, error));
    assert_eq!(
        live(),
        baseline,
        "pass {pass}: preview leaves no byte behind"
    );
}

/// Encodes `document` and checks that reading and freeing the result leaves no byte behind.
fn encode_leaves_nothing(document: &[u8], baseline: isize, pass: i32) {
    // SAFETY: the pointers cover the live document and profile slices, and the absent options are a null pointer with length zero.
    let result = unsafe {
        slipkit_encode(
            document.as_ptr(),
            document.len(),
            PROFILE.as_ptr(),
            PROFILE.len(),
            std::ptr::null(),
            0,
        )
    };
    assert!(!result.is_null(), "a call returns a result, never null");
    // SAFETY: the result is live.
    let (bytes, json, error) = unsafe { take(result) };
    assert!(!bytes.is_empty(), "the encode produced printer bytes");
    assert!(!json.is_empty(), "the encode produced a report");
    assert!(error.is_empty(), "a successful encode carries no error");
    drop((bytes, json, error));
    assert_eq!(
        live(),
        baseline,
        "pass {pass}: encode leaves no byte behind"
    );
}

/// Draws a failing document and checks that reading and freeing the result leaves no byte behind.
fn failure_leaves_nothing(document: &[u8], baseline: isize, pass: i32) {
    // SAFETY: the pointers cover the live document and profile slices, and the absent options are a null pointer with length zero.
    let result = unsafe {
        slipkit_preview(
            document.as_ptr(),
            document.len(),
            PROFILE.as_ptr(),
            PROFILE.len(),
            std::ptr::null(),
            0,
        )
    };
    assert!(!result.is_null(), "a call returns a result, never null");
    // SAFETY: the result is live.
    let (bytes, json, error) = unsafe { take(result) };
    assert!(bytes.is_empty(), "a failed preview carries no PNG");
    assert!(json.is_empty(), "a failed preview carries no report");
    assert!(!error.is_empty(), "a failed preview carries an error");
    drop((bytes, json, error));
    assert_eq!(
        live(),
        baseline,
        "pass {pass}: the error leaves no byte behind"
    );
}

/// Prints to an address with no port number and checks that reading and freeing the result leaves no byte behind.
fn print_failure_leaves_nothing(baseline: isize, pass: i32) {
    const ADDRESS: &str = "127.0.0.1:abc";
    // SAFETY: the pointers cover the live address, document and profile slices, and the absent options are a null pointer with length zero.
    let result = unsafe {
        slipkit_print_tcp(
            ADDRESS.as_ptr(),
            ADDRESS.len(),
            FIXTURE.as_ptr(),
            FIXTURE.len(),
            PROFILE.as_ptr(),
            PROFILE.len(),
            std::ptr::null(),
            0,
        )
    };
    assert!(!result.is_null(), "a call returns a result, never null");
    // SAFETY: the result is live.
    let (bytes, json, error) = unsafe { take(result) };
    assert!(bytes.is_empty(), "a failed print carries no bytes");
    assert!(json.is_empty(), "a failed print carries no report");
    assert!(!error.is_empty(), "a failed print carries an error");
    drop((bytes, json, error));
    assert_eq!(
        live(),
        baseline,
        "pass {pass}: a print error leaves no byte behind"
    );
}

/// Lists the profiles and checks that reading and freeing the result leaves no byte behind.
fn profiles_leaves_nothing(baseline: isize, pass: i32) {
    let result = slipkit_profiles();
    assert!(!result.is_null(), "a call returns a result, never null");
    // SAFETY: the result is live.
    let (bytes, json, error) = unsafe { take(result) };
    assert!(bytes.is_empty(), "profiles returns no bytes");
    assert!(!json.is_empty(), "profiles returns a JSON array");
    assert!(error.is_empty(), "a successful call carries no error");
    drop((bytes, json, error));
    assert_eq!(
        live(),
        baseline,
        "pass {pass}: profiles leaves no byte behind"
    );
}

#[test]
fn a_freed_result_leaves_no_memory_behind() {
    let document = FIXTURE.as_bytes();
    let failing = OTHER_SCHEMA.as_bytes();
    for _ in 0..2 {
        // SAFETY: the pointers cover the live document and profile slices, and the absent options are a null pointer with length zero.
        let result = unsafe {
            slipkit_preview(
                document.as_ptr(),
                document.len(),
                PROFILE.as_ptr(),
                PROFILE.len(),
                std::ptr::null(),
                0,
            )
        };
        assert!(!result.is_null(), "a call returns a result, never null");
        // SAFETY: the result is live.
        let (bytes, json, error) = unsafe { take(result) };
        assert!(!bytes.is_empty(), "the warm-up produced a PNG");
        assert!(json.is_empty(), "a preview carries no report");
        assert!(error.is_empty(), "a successful preview carries no error");
        drop((bytes, json, error));
    }
    let baseline = live();
    for pass in 0..3 {
        preview_leaves_nothing(document, baseline, pass);
        encode_leaves_nothing(document, baseline, pass);
        failure_leaves_nothing(failing, baseline, pass);
        profiles_leaves_nothing(baseline, pass);
        print_failure_leaves_nothing(baseline, pass);
    }
    // SAFETY: a null pointer is the documented no-op of the free.
    unsafe { slipkit_result_free(std::ptr::null_mut()) };
    assert_eq!(live(), baseline, "freeing a null result changes nothing");
}
