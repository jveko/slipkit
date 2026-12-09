import 'dart:convert';
import 'dart:typed_data';

import 'package:meta/meta.dart';

import 'exceptions.dart';
import 'native.dart';
import 'nodes.dart';
import 'options.dart';
import 'profiles.dart';
import 'report.dart';

/// Encodes receipts through the native library.
final class Slipkit {
  const Slipkit._();

  /// Encodes [receipt] for [profile] and reports what lowering did.
  ///
  /// The profile is a bundled name, which the library resolves by id, name,
  /// alias and vendor prefix, or a full profile JSON object. Without
  /// [options] the library uses its defaults.
  ///
  /// # Errors
  ///
  /// Throws a [SlipkitException] when the document, the profile name, the
  /// options or the encoding fails, when the library returns a report this
  /// package cannot parse, and when the native library speaks a different ABI
  /// version.
  static Future<EncodeResult> encode(
    Receipt receipt, {
    required String profile,
    RenderOptions? options,
  }) {
    final document = jsonEncode(receipt.toJson());
    final optionsJson = options == null ? null : jsonEncode(options.toJson());
    return callNative(() {
      final outputs = encodeDocument(document, profile, optionsJson);
      return EncodeResult(outputs.bytes!, parseReportBody(outputs.json!));
    });
  }

  /// Draws [receipt] for [profile] as a PNG.
  ///
  /// The image has the printable width of the profile's paper and the full
  /// height of the job. Without [options] the library uses its defaults.
  ///
  /// # Errors
  ///
  /// Throws a [SlipkitException] when the document, the profile name, the
  /// options or the drawing fails, and when the native library speaks a
  /// different ABI version.
  static Future<Uint8List> preview(
    Receipt receipt, {
    required String profile,
    RenderOptions? options,
  }) {
    final document = jsonEncode(receipt.toJson());
    final optionsJson = options == null ? null : jsonEncode(options.toJson());
    return callNative(
      () => previewDocument(document, profile, optionsJson).bytes!,
    );
  }

  /// Lists every bundled printer profile.
  ///
  /// # Errors
  ///
  /// Throws a [SlipkitException] when the library reports no list or an entry
  /// with a protocol this package does not know, and when the native library
  /// speaks a different ABI version.
  static Future<List<ProfileInfo>> profiles() => callNative(() {
    final outputs = profileList();
    return [
      for (final profile in jsonDecode(outputs.json!) as List<Object?>)
        ProfileInfo.fromJson(profile as Map<String, Object?>),
    ];
  });

  /// Points a printer at [address] for [profile].
  ///
  /// The address is a host name or address with an optional port, such as
  /// `printer.local:9100`. This call reads no address and opens no connection,
  /// so a bad address fails [Printer.print], not this call. Without [options]
  /// the library uses its defaults.
  static Future<Printer> tcp(
    String address, {
    required String profile,
    RenderOptions? options,
  }) async => Printer._(address, profile, options);
}

/// A printer that prints one receipt per call.
///
/// Every call opens its own connection and sends the whole job, so one printer
/// serves any number of receipts in a row.
final class Printer {
  const Printer._(this._address, this._profile, this._options);

  final String _address;
  final String _profile;
  final RenderOptions? _options;

  /// Prints [receipt] and returns what lowering did.
  ///
  /// # Errors
  ///
  /// Throws a [SlipkitException] when the document, the profile name, the
  /// options or the job fails, when the library returns a report this package
  /// cannot parse, and when the native library speaks a different ABI version.
  /// A failed job carries [SlipkitException.printed], which says how much of it
  /// may have reached the printer, and a report that does not parse after a
  /// completed job carries [Printed.maybe].
  Future<Report> print(Receipt receipt) {
    final document = jsonEncode(receipt.toJson());
    final options = _options;
    final optionsJson = options == null ? null : jsonEncode(options.toJson());
    return callNative(() {
      final outputs = printDocument(_address, document, _profile, optionsJson);
      return parseReportBody(outputs.json!, printed: Printed.maybe);
    });
  }
}

/// Parses the report body of one call.
///
/// A body this package cannot parse becomes a [SlipkitException] with
/// [ErrorKind.internal], never a bare parse error. [printed] is what the
/// wrapped error answers for the job: null when nothing may have printed,
/// [Printed.maybe] after a print.
@visibleForTesting
Report parseReportBody(String body, {Printed? printed}) {
  try {
    return Report.fromJson(jsonDecode(body) as Map<String, Object?>);
  } on FormatException catch (error) {
    throw _unparsableReport(error, printed);
  } on TypeError catch (error) {
    throw _unparsableReport(error, printed);
  }
}

/// Wraps a report parse failure as an internal error.
SlipkitException _unparsableReport(Object error, Printed? printed) =>
    SlipkitException(
      kind: ErrorKind.internal,
      printed: printed,
      message:
          'the native library returned a report this package cannot '
          'parse: $error',
    );

/// The printer bytes of one document and the report of the job.
final class EncodeResult {
  /// Builds a result from its parts.
  const EncodeResult(this.bytes, this.report);

  /// The bytes the printer receives.
  final Uint8List bytes;

  /// What lowering did to print the document.
  final Report report;
}
