import 'dart:convert';
import 'dart:ffi';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';
import 'package:meta/meta.dart';

import 'bindings.g.dart';
import 'exceptions.dart';

/// The ABI version this package speaks.
///
/// The header defines the same number as `SLIPKIT_ABI_VERSION`, and every call
/// compares the library's number with it before it runs.
const int slipkitAbiVersion = 1;

/// How many results every call has allocated in total.
///
/// Only [callNativeChecked] moves the total, so a call that runs off the
/// helper moves neither counter the getters report.
@visibleForTesting
int get debugResultsAllocated => _totalAllocated;

/// How many results every call has freed in total.
///
/// Only [callNativeChecked] moves the total, so a call that runs off the
/// helper moves neither counter the getters report.
@visibleForTesting
int get debugResultsFreed => _totalFreed;

/// The results every call has allocated in total.
int _totalAllocated = 0;

/// The results every call has freed in total.
int _totalFreed = 0;

/// The results this isolate has allocated.
///
/// [_runCall] moves it, and [callNativeChecked] adds the started isolate's
/// copy to [_totalAllocated].
int _allocated = 0;

/// The results this isolate has freed.
///
/// [_runCall] moves it, and [callNativeChecked] adds the started isolate's
/// copy to [_totalFreed].
int _freed = 0;

/// The outputs of one native call.
final class CallOutputs {
  /// Builds the outputs of one call.
  const CallOutputs({this.bytes, this.json});

  /// The output bytes, or null when the call has none.
  final Uint8List? bytes;

  /// The output JSON text, or null when the call has none.
  final String? json;
}

/// Runs [body] on a background isolate and returns its result.
///
/// A body may block, so it runs off the calling isolate. A failure of any kind
/// is rethrown here after the result counters are added up.
Future<T> callNative<T>(T Function() body) =>
    callNativeChecked(slipkit_abi_version, body);

/// Runs [body] on a background isolate after checking the library's ABI
/// version.
///
/// The body's result counters are added to [debugResultsAllocated] and
/// [debugResultsFreed] even when the body throws, so the caller sees every
/// result the isolate allocated and freed. These are the only counters the
/// totals follow, so a call made off this helper moves neither total.
/// [version] is the version source, so a test can pass a number the library
/// does not report.
@visibleForTesting
Future<T> callNativeChecked<T>(
  int Function() version,
  T Function() body,
) async {
  final reply = await Isolate.run<_Reply<T>>(() {
    checkAbiVersion(version());
    final allocated = _allocated;
    final freed = _freed;
    try {
      return _Reply<T>(body(), null, _allocated - allocated, _freed - freed);
    } catch (error) {
      return _Reply<T>(null, error, _allocated - allocated, _freed - freed);
    }
  });
  _totalAllocated += reply.allocated;
  _totalFreed += reply.freed;
  final error = reply.error;
  if (error != null) {
    throw error;
  }
  return reply.value as T;
}

/// The reply one background isolate sends back.
final class _Reply<T> {
  const _Reply(this.value, this.error, this.allocated, this.freed);

  final T? value;
  final Object? error;
  final int allocated;
  final int freed;
}

/// Refuses a library whose ABI version is not [slipkitAbiVersion].
@visibleForTesting
void checkAbiVersion(int library) {
  if (library != slipkitAbiVersion) {
    throwAbiMismatch(library, slipkitAbiVersion);
  }
}

/// Throws the mismatch between the library's number and the expected one.
Never throwAbiMismatch(int library, int expected) {
  throw SlipkitException(
    kind: ErrorKind.abiMismatch,
    message:
        'the native library speaks ABI version $library, '
        'expected $expected',
  );
}

/// Encodes [document] for [profile], with [options] as options JSON or null.
CallOutputs encodeDocument(String document, String profile, String? options) {
  final arguments = _Arguments();
  try {
    final documentArg = arguments.add(document);
    final profileArg = arguments.add(profile);
    final optionsArg = arguments.add(options);
    return _runCall(
      () => slipkit_encode(
        documentArg.pointer,
        documentArg.length,
        profileArg.pointer,
        profileArg.length,
        optionsArg.pointer,
        optionsArg.length,
      ),
    );
  } finally {
    arguments.free();
  }
}

/// Draws [document] for [profile], with [options] as options JSON or null.
CallOutputs previewDocument(String document, String profile, String? options) {
  final arguments = _Arguments();
  try {
    final documentArg = arguments.add(document);
    final profileArg = arguments.add(profile);
    final optionsArg = arguments.add(options);
    return _runCall(
      () => slipkit_preview(
        documentArg.pointer,
        documentArg.length,
        profileArg.pointer,
        profileArg.length,
        optionsArg.pointer,
        optionsArg.length,
      ),
    );
  } finally {
    arguments.free();
  }
}

/// Prints [document] to [address] with [profile].
CallOutputs printDocument(
  String address,
  String document,
  String profile,
  String? options,
) {
  final arguments = _Arguments();
  try {
    final addressArg = arguments.add(address);
    final documentArg = arguments.add(document);
    final profileArg = arguments.add(profile);
    final optionsArg = arguments.add(options);
    return _runCall(
      () => slipkit_print_tcp(
        addressArg.pointer,
        addressArg.length,
        documentArg.pointer,
        documentArg.length,
        profileArg.pointer,
        profileArg.length,
        optionsArg.pointer,
        optionsArg.length,
      ),
    );
  } finally {
    arguments.free();
  }
}

/// Returns every bundled profile as a JSON array.
CallOutputs profileList() => _runCall(slipkit_profiles);

/// Draws a document from a pointer the caller owns.
///
/// The pointer is passed as given, with a null options pointer. A test uses it
/// to reach the ABI's input checks.
@visibleForTesting
CallOutputs rawPreviewForTest(
  Pointer<Uint8> document,
  int documentLength,
  String profile,
) {
  final arguments = _Arguments();
  try {
    final profileArg = arguments.add(profile);
    return _runCall(
      () => slipkit_preview(
        document,
        documentLength,
        profileArg.pointer,
        profileArg.length,
        nullptr,
        0,
      ),
    );
  } finally {
    arguments.free();
  }
}

/// Runs one export and copies its outputs out.
///
/// The result is freed whether the call succeeds or fails. This isolate's
/// counters move once at the allocation and once at the free, and
/// [callNativeChecked] adds them to the totals.
CallOutputs _runCall(Pointer<SlipkitResult> Function() call) {
  final result = call();
  _allocated++;
  try {
    final error = _borrow(result, slipkit_result_error);
    if (error != null) {
      throw SlipkitException.parse(error);
    }
    final bytes = _borrow(result, slipkit_result_bytes);
    final json = _borrow(result, slipkit_result_json);
    return CallOutputs(
      bytes: bytes == null ? null : Uint8List.fromList(bytes),
      json: json == null ? null : utf8.decode(json),
    );
  } finally {
    slipkit_result_free(result);
    _freed++;
  }
}

/// Borrows one output buffer of [result], valid until the result is freed.
Uint8List? _borrow(
  Pointer<SlipkitResult> result,
  Pointer<Uint8> Function(Pointer<SlipkitResult>, Pointer<Size>) accessor,
) {
  final length = calloc<Size>();
  try {
    final pointer = accessor(result, length);
    if (pointer == nullptr) {
      return null;
    }
    return pointer.asTypedList(length.value);
  } finally {
    calloc.free(length);
  }
}

/// The native copies of one call's string arguments.
///
/// Each buffer stays alive until [free], which the call runs in a `finally`.
final class _Arguments {
  final List<Pointer<Uint8>> _buffers = [];

  /// Copies [value] into native memory and returns it with its byte length.
  ///
  /// A null or empty value becomes a null pointer with a length of zero, which
  /// the ABI reads as an absent argument.
  ({Pointer<Uint8> pointer, int length}) add(String? value) {
    if (value == null || value.isEmpty) {
      return (pointer: nullptr, length: 0);
    }
    final bytes = utf8.encode(value);
    final pointer = malloc<Uint8>(bytes.length);
    pointer.asTypedList(bytes.length).setAll(0, bytes);
    _buffers.add(pointer);
    return (pointer: pointer, length: bytes.length);
  }

  /// Frees every buffer this call allocated.
  void free() {
    for (final pointer in _buffers) {
      malloc.free(pointer);
    }
    _buffers.clear();
  }
}
