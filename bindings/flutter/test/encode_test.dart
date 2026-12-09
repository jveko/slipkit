import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:slipkit/slipkit.dart';
import 'package:slipkit/src/native.dart';
import 'package:test/test.dart';

import 'receipts.dart';

Uint8List bytes(String name) =>
    File('test/fixtures/$name.bin').readAsBytesSync();
Uint8List png(String name) => File('test/fixtures/$name.png').readAsBytesSync();
Map<String, Object?> reportFixture(String name) =>
    jsonDecode(File('test/fixtures/$name.report.json').readAsStringSync())
        as Map<String, Object?>;

void main() {
  for (final profile in ['tm-t88v', 'tsp100iv', 'generic-80mm']) {
    test('encode matches the rust output on $profile', () async {
      final out = await Slipkit.encode(kitchenSinkReceipt(), profile: profile);
      expect(out.bytes, bytes('receipt.$profile'));
      expect(out.report.toJson(), reportFixture('receipt.$profile'));
    });
  }

  test('raster mode matches the rust output on generic-80mm', () async {
    final out = await Slipkit.encode(
      kitchenSinkReceipt(),
      profile: 'generic-80mm',
      options: const RenderOptions(mode: RenderMode.raster),
    );
    expect(out.bytes, bytes('receipt.generic-80mm.raster'));
    expect(out.report.toJson(), reportFixture('receipt.generic-80mm.raster'));
  });

  for (final profile in ['tm-t88v', 'tsp100iv', 'generic-80mm']) {
    test('preview matches the rust png on $profile', () async {
      final out = await Slipkit.preview(kitchenSinkReceipt(), profile: profile);
      expect(out, png('receipt.$profile'));
    });
  }

  test('the raster preview on TSP100IV differs from the default', () async {
    final auto = await Slipkit.preview(
      kitchenSinkReceipt(),
      profile: 'TSP100IV',
    );
    final raster = await Slipkit.preview(
      kitchenSinkReceipt(),
      profile: 'TSP100IV',
      options: const RenderOptions(mode: RenderMode.raster),
    );
    expect(raster, png('receipt.tsp100iv.raster'));
    expect(raster, isNot(equals(auto)));
  });

  test('the substitutions receipt carries both substitutions', () async {
    final out = await Slipkit.encode(
      substitutionsReceipt(),
      profile: 'generic-80mm',
    );
    expect(out.bytes, bytes('substitutions.generic-80mm'));
    expect(out.report.toJson(), reportFixture('substitutions.generic-80mm'));
  });

  test('every substitution kind parses', () {
    SubstitutionKind kind(Map<String, Object?> entry) => Report.fromJson({
      'raster_bands': [],
      'substitutions': [entry],
    }).substitutions.single.kind;
    expect(
      kind({
        'node': 'n',
        'kind': 'cut_mode',
        'requested': 'full',
        'printed': 'partial',
      }),
      isA<CutModeSubstitution>(),
    );
    expect(
      (kind({
        'node': 'n',
        'kind': 'cut_as_feed',
        'lines': 4,
      }) as CutAsFeedSubstitution).lines,
      4,
    );
    expect(
      kind({'node': 'n', 'kind': 'cut_as_tear_off'}),
      isA<CutAsTearOffSubstitution>(),
    );
    expect(
      kind({'node': 'n', 'kind': 'drawer_dropped'}),
      isA<DrawerDroppedSubstitution>(),
    );
    expect(
      (kind({
        'node': 'n',
        'kind': 'barcode_module',
        'requested': 3,
        'printed': 2,
      }) as BarcodeModuleSubstitution).printed,
      2,
    );
    expect(
      kind({'node': 'n', 'kind': 'clear_space_dropped'}),
      isA<ClearSpaceDroppedSubstitution>(),
    );
    expect(
      kind({'node': 'n', 'kind': 'text_clipped'}),
      isA<TextClippedSubstitution>(),
    );
    expect(
      kind({'node': 'n', 'kind': 'text_ellipsized'}),
      isA<TextEllipsizedSubstitution>(),
    );
    expect(
      (kind({'node': 'n', 'kind': 'future_kind'}) as OtherSubstitution).name,
      'future_kind',
    );
  });

  test('a document with a raster band reports it', () async {
    final out = await Slipkit.encode(kitchenSinkReceipt(), profile: 'tm-t88v');
    expect(out.report.rasterBands.single.nodes, ['root.children[4]']);
    expect(out.report.rasterBands.single.reason, isNotEmpty);
  });

  test('options serialize with the facade names', () {
    expect(const RenderOptions().toJson(), {
      'mode': 'auto',
      'drawer_on_ms': 100,
      'drawer_off_ms': 500,
    });
    expect(
      const RenderOptions(mode: RenderMode.native, cutFeedLines: 2).toJson(),
      {
        'mode': 'native',
        'cut_feed_lines': 2,
        'drawer_on_ms': 100,
        'drawer_off_ms': 500,
      },
    );
  });

  test('every abi kind parses', () {
    SlipkitException parse(Map<String, Object?> body) => SlipkitException.parse(
      Uint8List.fromList(utf8.encode(jsonEncode(body))),
    );
    const kinds = <String, ErrorKind>{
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
    for (final entry in kinds.entries) {
      final error = parse({
        'kind': entry.key,
        'message': 'bad',
        'path': 'root',
      });
      expect(error.kind, entry.value, reason: entry.key);
      expect(error.kind.json, entry.key, reason: entry.key);
      expect(error.message, 'bad');
      expect(error.path, 'root');
      expect(error.rawKind, entry.key);
      expect(error.printed, isNull);
    }
    final unknown = parse({'kind': 'something_new', 'message': 'bad'});
    expect(unknown.kind, ErrorKind.unknown);
    expect(unknown.rawKind, 'something_new');
    for (final spelling in ['unknown', 'abi_mismatch']) {
      expect(
        parse({'kind': spelling, 'message': 'bad'}).kind,
        ErrorKind.unknown,
      );
    }
    expect(
      parse({'kind': 'transport', 'message': 'bad', 'printed': 'nothing'})
          .printed,
      Printed.nothing,
    );
    expect(
      parse({'kind': 'transport', 'message': 'bad', 'printed': 'maybe'})
          .printed,
      Printed.maybe,
    );
    expect(
      parse({'kind': 'transport', 'message': 'bad', 'printed': 'later'})
          .printed,
      Printed.maybe,
    );
    expect(
      parse({
        'kind': 'invalid_value',
        'message': 'bad',
        'path': 'root.pin',
        'printed': 'maybe',
      }).toString(),
      allOf(
        contains('invalid_value'),
        contains('bad'),
        contains('root.pin'),
        contains('maybe'),
      ),
    );
    expect(ErrorKind.unknown.json, 'unknown');
    expect(Printed.nothing.json, 'nothing');
    expect(parse({'message': 'bad'}).rawKind, '');
    final nothing = parse({
      'kind': 'transport',
      'message': 'bad',
      'printed': 'nothing',
    });
    expect(nothing.printed, Printed.nothing);
    expect(nothing.printed!.json, 'nothing');
  });

  test('a library with another abi version is refused', () async {
    await expectLater(
      callNativeChecked(() => 2, () => fail('the body ran')),
      throwsA(
        isA<SlipkitException>()
            .having((e) => e.kind, 'kind', ErrorKind.abiMismatch)
            .having((e) => e.rawKind, 'rawKind', 'abi_mismatch')
            .having(
              (e) => e.message,
              'message',
              allOf(contains('version 2'), contains('expected 1')),
            ),
      ),
    );
  });

  test('an unknown profile is a typed error', () async {
    await expectLater(
      Slipkit.encode(kitchenSinkReceipt(), profile: 'NoSuchProfile'),
      throwsA(
        isA<SlipkitException>()
            .having((e) => e.kind, 'kind', ErrorKind.unknownProfile)
            .having((e) => e.rawKind, 'rawKind', 'unknown_profile'),
      ),
    );
  });

  test('a call counts the result it allocates and frees', () async {
    final allocated = debugResultsAllocated;
    final freed = debugResultsFreed;
    await callNative(
      () => encodeDocument(
        jsonEncode(const Receipt([]).toJson()),
        'TM-T88V',
        null,
      ),
    );
    expect(debugResultsAllocated, allocated + 1);
    expect(debugResultsFreed, freed + 1);
    await expectLater(
      callNative(() => encodeDocument('{', 'TM-T88V', null)),
      throwsA(isA<SlipkitException>()),
    );
    expect(debugResultsAllocated, allocated + 2);
    expect(debugResultsFreed, freed + 2);
  });

  test('a call hands back the outputs the library sends', () async {
    final profiles = await callNative(profileList);
    expect(profiles.bytes, isNull);
    expect(jsonDecode(profiles.json!), isA<List<Object?>>());
    final preview = await callNative(
      () => previewDocument(
        jsonEncode(kitchenSinkReceipt().toJson()),
        'TM-T88V',
        null,
      ),
    );
    expect(preview.bytes, isNotNull);
    expect(preview.json, isNull);
  });

  test('a report writes raw commands and omits the empty list', () {
    final body = <String, Object?>{
      'raster_bands': <Object?>[],
      'substitutions': <Object?>[],
      'raw_commands': [
        {'node': 'root.children[0]', 'bytes': 3},
      ],
    };
    final report = Report.fromJson(body);
    expect(report.rawCommands.single.node, 'root.children[0]');
    expect(report.rawCommands.single.bytes, 3);
    expect(report.toJson(), body);
    expect(
      Report.fromJson({
        'raster_bands': <Object?>[],
        'substitutions': <Object?>[],
      }).toJson(),
      {'raster_bands': <Object?>[], 'substitutions': <Object?>[]},
    );
  });

  test('every substitution kind writes its body back', () {
    const entries = <Map<String, Object?>>[
      {
        'node': 'n',
        'kind': 'cut_mode',
        'requested': 'full',
        'printed': 'partial',
      },
      {'node': 'n', 'kind': 'cut_as_feed', 'lines': 4},
      {'node': 'n', 'kind': 'cut_as_tear_off'},
      {'node': 'n', 'kind': 'drawer_dropped'},
      {'node': 'n', 'kind': 'barcode_module', 'requested': 3, 'printed': 2},
      {'node': 'n', 'kind': 'clear_space_dropped'},
      {'node': 'n', 'kind': 'text_clipped'},
      {'node': 'n', 'kind': 'text_ellipsized'},
      {'node': 'n', 'kind': 'future_kind'},
    ];
    for (final entry in entries) {
      final report = Report.fromJson({
        'raster_bands': <Object?>[],
        'substitutions': [entry],
      });
      expect(
        report.substitutions.single.kind.name,
        entry['kind'],
        reason: '${entry['kind']}',
      );
      expect(report.toJson(), {
        'raster_bands': <Object?>[],
        'substitutions': [entry],
      }, reason: '${entry['kind']}');
    }
  });

  test('an unknown cut mode parses as another substitution', () {
    final entry = <String, Object?>{
      'node': 'n',
      'kind': 'cut_mode',
      'requested': 'zigzag',
      'printed': 'full',
    };
    final report = Report.fromJson({
      'raster_bands': <Object?>[],
      'substitutions': [entry],
    });
    final kind = report.substitutions.single.kind;
    expect(kind, isA<OtherSubstitution>());
    expect(kind.name, 'cut_mode');
    expect(report.toJson(), {
      'raster_bands': <Object?>[],
      'substitutions': [entry],
    });
  });

  test(
    'a known kind with fields that do not parse is another substitution',
    () {
      final entry = <String, Object?>{
        'node': 'n',
        'kind': 'cut_as_feed',
        'lines': 'four',
      };
      final report = Report.fromJson({
        'raster_bands': <Object?>[],
        'substitutions': [entry],
      });
      final kind = report.substitutions.single.kind;
      expect(kind, isA<OtherSubstitution>());
      expect(kind.name, 'cut_as_feed');
      expect(report.toJson(), {
        'raster_bands': <Object?>[],
        'substitutions': [entry],
      });
    },
  );

  test('a future kind keeps the fields the library gives it', () {
    final entry = <String, Object?>{
      'node': 'n',
      'kind': 'future_kind',
      'weight': 3,
      'label': 'x',
    };
    final report = Report.fromJson({
      'raster_bands': <Object?>[],
      'substitutions': [entry],
    });
    expect(report.substitutions.single.kind, isA<OtherSubstitution>());
    expect(report.toJson(), {
      'raster_bands': <Object?>[],
      'substitutions': [entry],
    });
  });

  test('a report that fails to parse is an internal error', () {
    for (final body in ['{', '{"raster_bands": 1}']) {
      expect(
        () => parseReportBody(body),
        throwsA(
          isA<SlipkitException>()
              .having((error) => error.kind, 'kind', ErrorKind.internal)
              .having((error) => error.printed, 'printed', isNull),
        ),
        reason: body,
      );
      expect(
        () => parseReportBody(body, printed: Printed.maybe),
        throwsA(
          isA<SlipkitException>()
              .having((error) => error.kind, 'kind', ErrorKind.internal)
              .having((error) => error.printed, 'printed', Printed.maybe),
        ),
        reason: body,
      );
    }
  });
}
