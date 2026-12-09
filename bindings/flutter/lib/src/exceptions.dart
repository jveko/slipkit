import 'dart:convert';
import 'dart:typed_data';

/// What went wrong, as the library reports it.
///
/// The spellings are the ABI's snake_case strings. [unknown] is a kind this
/// package does not know, and [abiMismatch] is the package refusing a native
/// library whose version differs.
enum ErrorKind {
  /// An argument was not what the ABI expects.
  invalidInput('invalid_input'),

  /// The document is not valid JSON.
  invalidJson('invalid_json'),

  /// The document does not match the document schema.
  schema('schema'),

  /// A value in the document is out of range or unsupported.
  invalidValue('invalid_value'),

  /// The document cannot be drawn.
  render('render'),

  /// The profile cannot print part of the document.
  unsupported('unsupported'),

  /// No bundled profile matches the requested name.
  unknownProfile('unknown_profile'),

  /// The requested name matches more than one profile.
  ambiguousProfile('ambiguous_profile'),

  /// The job could not reach or stay on the printer.
  transport('transport'),

  /// The library failed in a way that reports a defect.
  internal('internal'),

  /// The library reported a kind this package does not know.
  unknown('unknown'),

  /// The native library speaks a different ABI version.
  abiMismatch('abi_mismatch');

  const ErrorKind(this.json);

  /// The spelling in the ABI's error body.
  final String json;
}

/// How much of a failed print may have reached the printer.
enum Printed {
  /// No byte of the job can have reached the printer.
  nothing('nothing'),

  /// A retry may duplicate a receipt.
  maybe('maybe');

  const Printed(this.json);

  /// The spelling in the ABI's error body.
  final String json;
}

/// The ABI spellings this package maps to an [ErrorKind].
///
/// [ErrorKind.unknown] and [ErrorKind.abiMismatch] are not spellings a body
/// can carry, so a body that names them still parses as unknown.
const Map<String, ErrorKind> _fromAbi = {
  'invalid_input': ErrorKind.invalidInput,
  'invalid_json': ErrorKind.invalidJson,
  'schema': ErrorKind.schema,
  'invalid_value': ErrorKind.invalidValue,
  'render': ErrorKind.render,
  'unsupported': ErrorKind.unsupported,
  'unknown_profile': ErrorKind.unknownProfile,
  'ambiguous_profile': ErrorKind.ambiguousProfile,
  'transport': ErrorKind.transport,
  'internal': ErrorKind.internal,
};

/// A failure reported by the native library or by this package.
///
/// The [kind] is the field to match on. [message] is human-readable text that
/// is not stable. [path] names the offending node or value when the library
/// names one. [printed] appears only on errors from a print, and it answers
/// how much of the job may have reached the printer. [rawKind] keeps the
/// library's own spelling for a log line.
final class SlipkitException implements Exception {
  /// Builds an exception from its parts.
  SlipkitException({
    required this.kind,
    required this.message,
    this.path,
    this.printed,
    String? rawKind,
  }) : rawKind = rawKind ?? kind.json;

  /// Parses the error body of one failed call.
  factory SlipkitException.parse(Uint8List body) {
    final json = jsonDecode(utf8.decode(body)) as Map<String, Object?>;
    final rawKind = json['kind'] as String? ?? '';
    return SlipkitException(
      kind: _fromAbi[rawKind] ?? ErrorKind.unknown,
      message: json['message'] as String? ?? '',
      path: json['path'] as String?,
      printed: switch (json['printed']) {
        'nothing' => Printed.nothing,
        'maybe' => Printed.maybe,
        null => null,
        _ => Printed.maybe,
      },
      rawKind: rawKind,
    );
  }

  /// The kind to match on.
  final ErrorKind kind;

  /// Human-readable text. It is not stable.
  final String message;

  /// Document path of the offending node or value, or null.
  final String? path;

  /// What may have printed, on print errors only.
  final Printed? printed;

  /// The library's own kind string, kept for logging.
  final String rawKind;

  @override
  String toString() {
    final buffer = StringBuffer('SlipkitException(${kind.json}): $message');
    if (path != null) {
      buffer.write(' at $path');
    }
    if (printed != null) {
      buffer.write(' (printed: ${printed!.json})');
    }
    return buffer.toString();
  }
}
