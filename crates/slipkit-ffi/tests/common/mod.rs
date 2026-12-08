#![allow(dead_code, missing_docs)] // Shared test rig.
#![allow(unsafe_code)] // The helper calls the unsafe C exports; tests that use it stay safe.

use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::Value;
use slipkit::profile;
use slipkit_cli::emu::{Config, Emulator, Job, JobSink};
use socket2::SockRef;

/// The receipt document the tests print and preview.
pub const FIXTURE: &str = include_str!("../fixtures/receipt.json");

/// Returns the receipt document.
pub fn fixture() -> &'static str {
    FIXTURE
}

/// The shape every result accessor has.
type Accessor = unsafe extern "C" fn(*const slipkit_ffi::SlipkitResult, *mut usize) -> *const u8;

/// Copies one output buffer out of a live result.
///
/// # Safety
///
/// `result` must come from an export and must not have been freed.
unsafe fn buffer(result: *const slipkit_ffi::SlipkitResult, accessor: Accessor) -> Vec<u8> {
    let mut len = 0;
    // SAFETY: `result` is live and `len` points to a live local.
    let pointer = unsafe { accessor(result, &mut len) };
    assert_eq!(
        pointer.is_null(),
        len == 0,
        "an empty output is a null pointer and only an empty output is null"
    );
    if pointer.is_null() {
        return Vec::new();
    }
    // SAFETY: the accessor returned a pointer to `len` readable bytes that stay valid until the result is freed.
    unsafe { std::slice::from_raw_parts(pointer, len) }.to_vec()
}

/// Calls the preview export and returns the owned result.
///
/// # Safety
///
/// Every non-null pointer must point to its length in bytes and stay alive for
/// the call.
unsafe fn call(
    document: *const u8,
    document_len: usize,
    profile: *const u8,
    profile_len: usize,
    options: *const u8,
    options_len: usize,
) -> *mut slipkit_ffi::SlipkitResult {
    // SAFETY: every pointer is live for the call and the lengths match the buffers.
    let result = unsafe {
        slipkit_ffi::slipkit_preview(
            document,
            document_len,
            profile,
            profile_len,
            options,
            options_len,
        )
    };
    assert!(!result.is_null(), "a call returns a result, never null");
    result
}

/// Returns the pointer and length of an optional text input.
fn split(text: Option<&str>) -> (*const u8, usize) {
    match text {
        Some(text) => (text.as_ptr(), text.len()),
        None => (ptr::null(), 0),
    }
}

/// Returns the pointer and length of an optional byte input.
fn split_bytes(bytes: Option<&[u8]>) -> (*const u8, usize) {
    match bytes {
        Some(bytes) => (bytes.as_ptr(), bytes.len()),
        None => (ptr::null(), 0),
    }
}

/// Reads the three buffers out of a result and frees it.
fn sides_of(result: *mut slipkit_ffi::SlipkitResult) -> (Vec<u8>, Vec<u8>, Option<Value>) {
    // SAFETY: the result is live and has not been freed.
    let bytes = unsafe { buffer(result, slipkit_ffi::slipkit_result_bytes) };
    // SAFETY: the result is live and has not been freed.
    let json = unsafe { buffer(result, slipkit_ffi::slipkit_result_json) };
    // SAFETY: the result is live and has not been freed.
    let error_bytes = unsafe { buffer(result, slipkit_ffi::slipkit_result_error) };
    // SAFETY: the result is owned by this helper and freed exactly once.
    unsafe { slipkit_ffi::slipkit_result_free(result) };
    let error = if error_bytes.is_empty() {
        assert!(
            !bytes.is_empty() || !json.is_empty(),
            "an output result carries at least one output"
        );
        None
    } else {
        assert!(
            bytes.is_empty() && json.is_empty(),
            "an error result carries no outputs"
        );
        Some(serde_json::from_slice(&error_bytes).expect("the error is JSON"))
    };
    (bytes, json, error)
}

/// Turns the copied buffers into the outputs or the parsed error.
fn into_result(bytes: Vec<u8>, error: Option<Value>) -> Result<Vec<u8>, Value> {
    match error {
        Some(error) => {
            assert!(bytes.is_empty(), "a failed call returns no bytes");
            Err(error)
        }
        None => Ok(bytes),
    }
}

/// Runs a preview with text inputs and returns the three buffers.
pub fn preview_sides(
    document: &str,
    profile: &str,
    options: Option<&str>,
) -> (Vec<u8>, Vec<u8>, Option<Value>) {
    let (options_pointer, options_len) = split(options);
    // SAFETY: every pointer refers to a live string for the call.
    let result = unsafe {
        call(
            document.as_ptr(),
            document.len(),
            profile.as_ptr(),
            profile.len(),
            options_pointer,
            options_len,
        )
    };
    sides_of(result)
}

/// Runs encode with text inputs and returns the printer bytes and report JSON.
pub fn encode(
    document: &str,
    profile: &str,
    options: Option<&str>,
) -> Result<(Vec<u8>, Vec<u8>), Value> {
    let (options_pointer, options_len) = split(options);
    // SAFETY: every pointer refers to a live string for the call.
    let result = unsafe {
        slipkit_ffi::slipkit_encode(
            document.as_ptr(),
            document.len(),
            profile.as_ptr(),
            profile.len(),
            options_pointer,
            options_len,
        )
    };
    assert!(!result.is_null(), "a call returns a result, never null");
    let (bytes, json, error) = sides_of(result);
    match error {
        Some(error) => Err(error),
        None => Ok((bytes, json)),
    }
}

/// Calls the profiles export and returns the JSON array.
pub fn profiles() -> Result<Vec<u8>, Value> {
    let result = slipkit_ffi::slipkit_profiles();
    assert!(!result.is_null(), "a call returns a result, never null");
    let (bytes, json, error) = sides_of(result);
    assert!(bytes.is_empty(), "profiles returns no bytes");
    match error {
        Some(error) => Err(error),
        None => Ok(json),
    }
}

/// Runs a preview and returns the PNG bytes or the parsed error.
pub fn preview(document: &str, profile: &str, options: Option<&str>) -> Result<Vec<u8>, Value> {
    let (bytes, json, error) = preview_sides(document, profile, options);
    assert!(json.is_empty(), "a preview returns no report");
    into_result(bytes, error)
}

/// Runs a preview with raw document and options bytes.
pub fn preview_bytes(
    document: &[u8],
    profile: &str,
    options: Option<&[u8]>,
) -> Result<Vec<u8>, Value> {
    let (options_pointer, options_len) = split_bytes(options);
    // SAFETY: every pointer refers to a live slice for the call.
    let result = unsafe {
        call(
            document.as_ptr(),
            document.len(),
            profile.as_ptr(),
            profile.len(),
            options_pointer,
            options_len,
        )
    };
    let (bytes, json, error) = sides_of(result);
    assert!(json.is_empty(), "a preview returns no report");
    into_result(bytes, error)
}

/// Runs a preview with raw document, profile and options bytes.
pub fn preview_raw(
    document: &[u8],
    profile: &[u8],
    options: Option<&[u8]>,
) -> Result<Vec<u8>, Value> {
    let (options_pointer, options_len) = split_bytes(options);
    // SAFETY: every pointer refers to a live slice for the call.
    let result = unsafe {
        call(
            document.as_ptr(),
            document.len(),
            profile.as_ptr(),
            profile.len(),
            options_pointer,
            options_len,
        )
    };
    let (bytes, json, error) = sides_of(result);
    assert!(json.is_empty(), "a preview returns no report");
    into_result(bytes, error)
}

/// Runs a preview with a null document pointer and the given length.
pub fn preview_null_document(len: usize, profile: &str) -> Result<Vec<u8>, Value> {
    // SAFETY: the document pointer is null on purpose, and the implementation rejects it before reading.
    let result = unsafe {
        call(
            ptr::null(),
            len,
            profile.as_ptr(),
            profile.len(),
            ptr::null(),
            0,
        )
    };
    let (bytes, json, error) = sides_of(result);
    assert!(json.is_empty(), "a preview returns no report");
    into_result(bytes, error)
}

/// Runs a preview of the fixture with a null options pointer and the given length.
pub fn preview_null_options(len: usize) -> Result<Vec<u8>, Value> {
    let profile = "TM-T88V";
    // SAFETY: the options pointer is null on purpose, and the implementation rejects it before reading.
    let result = unsafe {
        call(
            FIXTURE.as_ptr(),
            FIXTURE.len(),
            profile.as_ptr(),
            profile.len(),
            ptr::null(),
            len,
        )
    };
    let (bytes, json, error) = sides_of(result);
    assert!(json.is_empty(), "a preview returns no report");
    into_result(bytes, error)
}

/// Runs a preview whose document length is `usize::MAX`.
pub fn preview_length_too_long() -> Result<Vec<u8>, Value> {
    let profile = "TM-T88V";
    // SAFETY: the document length is `usize::MAX` on purpose, and the implementation rejects it before reading.
    let result = unsafe {
        call(
            FIXTURE.as_ptr(),
            usize::MAX,
            profile.as_ptr(),
            profile.len(),
            ptr::null(),
            0,
        )
    };
    let (bytes, json, error) = sides_of(result);
    assert!(json.is_empty(), "a preview returns no report");
    into_result(bytes, error)
}

/// Runs a preview, passes a null length to the byte accessor, and returns the bytes.
pub fn preview_and_check_null_len(document: &str, profile: &str) -> Vec<u8> {
    // SAFETY: every pointer refers to a live string for the call.
    let result = unsafe {
        call(
            document.as_ptr(),
            document.len(),
            profile.as_ptr(),
            profile.len(),
            ptr::null(),
            0,
        )
    };
    // SAFETY: the result is live, and a null length is the case under test.
    let without_len = unsafe { slipkit_ffi::slipkit_result_bytes(result, ptr::null_mut()) };
    assert!(
        without_len.is_null(),
        "an accessor without a length returns null"
    );
    // SAFETY: the result is live and has not been freed.
    let bytes = unsafe { buffer(result, slipkit_ffi::slipkit_result_bytes) };
    // SAFETY: the result is owned by this helper and freed exactly once.
    unsafe { slipkit_ffi::slipkit_result_free(result) };
    bytes
}

/// Calls every accessor with a null result and a live length.
pub fn null_result_accessors_are_safe() {
    for accessor in [
        slipkit_ffi::slipkit_result_bytes as Accessor,
        slipkit_ffi::slipkit_result_json,
        slipkit_ffi::slipkit_result_error,
    ] {
        let mut len = usize::MAX;
        // SAFETY: a null result and a live length are the case under test.
        let pointer = unsafe { accessor(ptr::null(), &mut len) };
        assert!(pointer.is_null(), "a null result returns no output");
        assert_eq!(len, 0, "a null result writes a zero length");
    }
    // SAFETY: a null result and a null length are the case under test.
    let pointer = unsafe { slipkit_ffi::slipkit_result_bytes(ptr::null(), ptr::null_mut()) };
    assert!(pointer.is_null(), "a null length returns no output");
}

/// Calls the free export with a null result.
pub fn free_null_is_a_no_op() {
    // SAFETY: a null free is documented to do nothing.
    unsafe { slipkit_ffi::slipkit_result_free(ptr::null_mut()) };
}

/// The longest a test waits for the emulator or a peer.
pub const WAIT: Duration = Duration::from_secs(10);

/// Calls the print export and returns the three buffers.
fn print_sides(
    address: &[u8],
    document: &[u8],
    profile: &[u8],
    options: Option<&[u8]>,
) -> (Vec<u8>, Vec<u8>, Option<Value>) {
    let (options_pointer, options_len) = split_bytes(options);
    // SAFETY: every pointer refers to a live slice for the call.
    let result = unsafe {
        slipkit_ffi::slipkit_print_tcp(
            address.as_ptr(),
            address.len(),
            document.as_ptr(),
            document.len(),
            profile.as_ptr(),
            profile.len(),
            options_pointer,
            options_len,
        )
    };
    assert!(!result.is_null(), "a call returns a result, never null");
    sides_of(result)
}

/// Turns a finished print into the report JSON or the parsed error.
fn print_report(sides: (Vec<u8>, Vec<u8>, Option<Value>)) -> Result<Vec<u8>, Value> {
    let (bytes, json, error) = sides;
    assert!(bytes.is_empty(), "a print returns no bytes");
    match error {
        Some(error) => Err(error),
        None => {
            assert!(!json.is_empty(), "a print returns a report");
            Ok(json)
        }
    }
}

/// Runs a print over TCP with text inputs and returns the report JSON.
pub fn print_tcp(
    address: &str,
    document: &str,
    profile: &str,
    options: Option<&str>,
) -> Result<Vec<u8>, Value> {
    print_report(print_sides(
        address.as_bytes(),
        document.as_bytes(),
        profile.as_bytes(),
        options.map(str::as_bytes),
    ))
}

/// Runs a print whose address is raw bytes and returns the report JSON.
pub fn print_tcp_bytes(
    address: &[u8],
    document: &str,
    profile: &str,
    options: Option<&str>,
) -> Result<Vec<u8>, Value> {
    print_report(print_sides(
        address,
        document.as_bytes(),
        profile.as_bytes(),
        options.map(str::as_bytes),
    ))
}

/// Sends every finished job to the waiting test.
pub struct Collected {
    /// The channel the test reads jobs from.
    pub jobs: Sender<Job>,
}

impl JobSink for Collected {
    fn job(&mut self, job: Job) {
        let _ = self.jobs.send(job);
    }

    fn log(&mut self, _line: &str) {}
}

/// Stops the emulator when it drops, including during a panic.
pub struct StopOnDrop<'a>(pub &'a Emulator);

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        self.0.stop();
    }
}

/// Creates an empty folder under the test's target directory.
pub fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the scratch folder can be created");
    dir
}

/// Runs an emulator of `profile_name` on a loopback port until `body` returns.
pub fn run_emulator(test: &str, profile_name: &str, body: impl FnOnce(&str, &Receiver<Job>)) {
    let profile = profile::find(profile_name).expect("the profile resolves");
    let mut config = Config::new(profile, scratch(test));
    config.bind = SocketAddr::from(([127, 0, 0, 1], 0));
    let emulator = Emulator::bind(config).expect("the emulator binds a loopback port");
    let address = emulator
        .local_addr()
        .expect("the emulator has an address")
        .to_string();
    let (jobs, received) = mpsc::channel();
    let mut sink = Collected { jobs };
    std::thread::scope(|scope| {
        let running = scope.spawn(|| emulator.run(&mut sink).expect("the emulator runs"));
        {
            let _guard = StopOnDrop(&emulator);
            body(&address, &received);
        }
        running.join().expect("the emulator thread ends");
    });
}

/// Waits for the next job the emulator finished.
pub fn next_job(jobs: &Receiver<Job>) -> Job {
    jobs.recv_timeout(WAIT)
        .expect("the emulator finished no job")
}

/// Binds a loopback peer that reads one byte and then resets the connection.
pub fn resetting_peer() -> (SocketAddr, JoinHandle<()>) {
    let listener =
        TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("the peer binds a loopback port");
    let address = listener.local_addr().expect("the peer has an address");
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("the printer connects");
        stream
            .set_read_timeout(Some(WAIT))
            .expect("the peer has a read limit");
        let mut first = [0u8; 1];
        stream
            .read_exact(&mut first)
            .expect("the printer sends bytes");
        SockRef::from(&stream)
            .set_linger(Some(Duration::ZERO))
            .expect("the peer resets instead of closing cleanly");
        drop(stream);
    });
    (address, handle)
}
