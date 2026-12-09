import 'nodes.dart';

/// What lowering did to print a document.
///
/// A report lists the bands a job printed as raster images and the silent
/// substitutions lowering made, so a caller can explain an output that
/// differs from the document. Reports are deterministic: the same document,
/// profile and options give the same entries in the same order. The [reason]
/// text is human-readable and not stable.
final class Report {
  /// Builds a report from its parts.
  const Report({
    required this.rasterBands,
    required this.substitutions,
    required this.rawCommands,
  });

  /// Parses the report JSON the library returns.
  ///
  /// A substitution kind whose fields do not parse becomes
  /// [OtherSubstitution], so a newer library's entry does not fail the report.
  factory Report.fromJson(Map<String, Object?> json) => Report(
    rasterBands: [
      for (final band in json['raster_bands'] as List)
        RasterBand.fromJson(band as Map<String, Object?>),
    ],
    substitutions: [
      for (final substitution in json['substitutions'] as List)
        Substitution.fromJson(substitution as Map<String, Object?>),
    ],
    rawCommands: [
      for (final command in json['raw_commands'] as List? ?? const [])
        RawCommand.fromJson(command as Map<String, Object?>),
    ],
  );

  /// Bands printed as a raster image, in print order.
  final List<RasterBand> rasterBands;

  /// Silent substitutions, in the order lowering reports them.
  final List<Substitution> substitutions;

  /// Raw nodes that sent bytes, in print order.
  ///
  /// The library omits the field when the list is empty, which is why
  /// [toJson] omits it too.
  final List<RawCommand> rawCommands;

  /// The report as the facade writes it.
  Map<String, Object?> toJson() {
    final json = <String, Object?>{
      'raster_bands': [for (final band in rasterBands) band.toJson()],
      'substitutions': [
        for (final substitution in substitutions) substitution.toJson(),
      ],
    };
    if (rawCommands.isNotEmpty) {
      json['raw_commands'] = [
        for (final command in rawCommands) command.toJson(),
      ];
    }
    return json;
  }
}

/// One band that printed as a raster image.
final class RasterBand {
  /// Builds a band from its parts.
  const RasterBand({
    required this.nodes,
    required this.top,
    required this.height,
    required this.reason,
    required this.bitmapBytes,
  });

  /// Parses one band of a report body.
  factory RasterBand.fromJson(Map<String, Object?> json) => RasterBand(
    nodes: [for (final node in json['nodes'] as List) node as String],
    top: json['top'] as int,
    height: json['height'] as int,
    reason: json['reason'] as String,
    bitmapBytes: json['bitmap_bytes'] as int,
  );

  /// Document paths of the band's nodes, in layout order.
  final List<String> nodes;

  /// Top edge in printer dots, where the bitmap starts on the paper.
  final int top;

  /// Bitmap height in dots.
  final int height;

  /// Why the band was drawn, as human-readable text.
  final String reason;

  /// Bitmap size in bytes before encoding.
  final int bitmapBytes;

  /// The band as the facade writes it.
  Map<String, Object?> toJson() => {
    'nodes': nodes,
    'top': top,
    'height': height,
    'reason': reason,
    'bitmap_bytes': bitmapBytes,
  };
}

/// One silent substitution: something printed other than the document asked.
final class Substitution {
  /// Builds a substitution from its parts.
  const Substitution({required this.node, required this.kind});

  /// Parses one entry of a report body.
  ///
  /// The kind's fields sit beside [node] in the body.
  factory Substitution.fromJson(Map<String, Object?> json) => Substitution(
    node: json['node'] as String,
    kind: SubstitutionKind.fromJson(json),
  );

  /// Document path of the node the substitution applies to.
  final String node;

  /// What changed.
  final SubstitutionKind kind;

  /// The substitution as the facade writes it.
  Map<String, Object?> toJson() => {'node': node, ...kind.toJson()};
}

/// The kinds of silent substitution.
///
/// A kind this package does not know parses as [OtherSubstitution], because
/// the report is documented as extensible.
sealed class SubstitutionKind {
  const SubstitutionKind();

  /// The kind's spelling in the report body.
  String get name;

  /// Parses the kind tag and its fields from one report entry.
  ///
  /// A kind this package knows parses into its class. A kind it does not know,
  /// and a known kind whose fields do not parse, parses as
  /// [OtherSubstitution] with the entry as the library wrote it.
  factory SubstitutionKind.fromJson(Map<String, Object?> json) {
    try {
      return switch (json['kind']) {
        'cut_mode' => CutModeSubstitution(
          requested: _cutMode(json['requested']),
          printed: _cutMode(json['printed']),
        ),
        'cut_as_feed' => CutAsFeedSubstitution(lines: json['lines'] as int),
        'cut_as_tear_off' => const CutAsTearOffSubstitution(),
        'drawer_dropped' => const DrawerDroppedSubstitution(),
        'barcode_module' => BarcodeModuleSubstitution(
          requested: json['requested'] as int,
          printed: json['printed'] as int,
        ),
        'clear_space_dropped' => const ClearSpaceDroppedSubstitution(),
        'text_clipped' => const TextClippedSubstitution(),
        'text_ellipsized' => const TextEllipsizedSubstitution(),
        _ => _other(json),
      };
    } on FormatException {
      return _other(json);
    } on TypeError {
      return _other(json);
    }
  }

  /// The kind and its fields, with the facade's names.
  Map<String, Object?> toJson();
}

/// A cut printed in the other mode because the profile lacks the requested one.
final class CutModeSubstitution extends SubstitutionKind {
  /// Builds a cut mode substitution.
  const CutModeSubstitution({required this.requested, required this.printed});

  /// The mode the document asked for.
  final CutMode requested;

  /// The mode the printer printed.
  final CutMode printed;

  @override
  String get name => 'cut_mode';

  @override
  Map<String, Object?> toJson() => {
    'kind': name,
    'requested': requested.json,
    'printed': printed.json,
  };
}

/// A cut printed as a paper feed because the profile has no cutter.
final class CutAsFeedSubstitution extends SubstitutionKind {
  /// Builds a cut as feed substitution.
  const CutAsFeedSubstitution({required this.lines});

  /// Feed lines printed in place of the cut.
  final int lines;

  @override
  String get name => 'cut_as_feed';

  @override
  Map<String, Object?> toJson() => {'kind': name, 'lines': lines};
}

/// A cut printed as a tear-off because the profile has a tear bar only.
final class CutAsTearOffSubstitution extends SubstitutionKind {
  /// Builds a cut as tear-off substitution.
  const CutAsTearOffSubstitution();

  @override
  String get name => 'cut_as_tear_off';

  @override
  Map<String, Object?> toJson() => {'kind': name};
}

/// A drawer node dropped because the profile cannot pulse a cash drawer.
final class DrawerDroppedSubstitution extends SubstitutionKind {
  /// Builds a dropped drawer substitution.
  const DrawerDroppedSubstitution();

  @override
  String get name => 'drawer_dropped';

  @override
  Map<String, Object?> toJson() => {'kind': name};
}

/// A barcode printed with a smaller module so it fits.
final class BarcodeModuleSubstitution extends SubstitutionKind {
  /// Builds a barcode module substitution.
  const BarcodeModuleSubstitution({
    required this.requested,
    required this.printed,
  });

  /// The module in dots before thinning.
  final int requested;

  /// The module in dots the barcode printed with.
  final int printed;

  @override
  String get name => 'barcode_module';

  @override
  Map<String, Object?> toJson() => {
    'kind': name,
    'requested': requested,
    'printed': printed,
  };
}

/// A code's clear space dropped beside an ink-bearing sibling.
final class ClearSpaceDroppedSubstitution extends SubstitutionKind {
  /// Builds a dropped clear space substitution.
  const ClearSpaceDroppedSubstitution();

  @override
  String get name => 'clear_space_dropped';

  @override
  Map<String, Object?> toJson() => {'kind': name};
}

/// A text line printed only as much as fits, with no marker.
final class TextClippedSubstitution extends SubstitutionKind {
  /// Builds a clipped text substitution.
  const TextClippedSubstitution();

  @override
  String get name => 'text_clipped';

  @override
  Map<String, Object?> toJson() => {'kind': name};
}

/// A text line ended with `...` because it did not fit.
final class TextEllipsizedSubstitution extends SubstitutionKind {
  /// Builds an ellipsized text substitution.
  const TextEllipsizedSubstitution();

  @override
  String get name => 'text_ellipsized';

  @override
  Map<String, Object?> toJson() => {'kind': name};
}

/// A substitution kind this package does not know.
///
/// The entry is kept as the library wrote it, so [toJson] writes every field
/// back and a future kind survives a round trip.
final class OtherSubstitution extends SubstitutionKind {
  /// Builds a substitution from the library's entry.
  const OtherSubstitution(this.name, this.raw);

  /// The library's kind string.
  @override
  final String name;

  /// The entry as the library wrote it, with every field of the kind.
  final Map<String, Object?> raw;

  @override
  Map<String, Object?> toJson() => raw;
}

/// One raw node that sent bytes.
final class RawCommand {
  /// Builds a raw command from its parts.
  const RawCommand({required this.node, required this.bytes});

  /// Parses one raw command of a report body.
  factory RawCommand.fromJson(Map<String, Object?> json) =>
      RawCommand(node: json['node'] as String, bytes: json['bytes'] as int);

  /// Document path of the raw node.
  final String node;

  /// Number of bytes sent to the printer.
  final int bytes;

  /// The raw command as the facade writes it.
  Map<String, Object?> toJson() => {'node': node, 'bytes': bytes};
}

/// The entry as [OtherSubstitution], with a name only when the kind is a string.
OtherSubstitution _other(Map<String, Object?> json) {
  final kind = json['kind'];
  return OtherSubstitution(kind is String ? kind : '', json);
}

/// Maps a cut mode spelling to its value.
CutMode _cutMode(Object? value) => CutMode.values.firstWhere(
  (mode) => mode.json == value,
  orElse: () => throw FormatException('unknown cut mode `$value` in a report'),
);
