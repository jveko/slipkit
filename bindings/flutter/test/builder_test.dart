import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:slipkit/src/nodes.dart';
import 'package:test/test.dart';

import 'receipts.dart';

Map<String, Object?> fixture(String name) =>
    jsonDecode(File('test/fixtures/$name.json').readAsStringSync())
        as Map<String, Object?>;

void main() {
  test('the receipt equals the rust builder output', () {
    expect(kitchenSinkReceipt().toJson(), fixture('receipt'));
  });

  test('the substitutions receipt equals the rust builder output', () {
    expect(substitutionsReceipt().toJson(), fixture('substitutions'));
  });

  test('an empty receipt is an empty column', () {
    expect(Receipt(const []).toJson(), {
      'schema': 1,
      'root': {'type': 'column'},
    });
  });

  test('unset fields are omitted and set fields use their json names', () {
    final json = Text(
      'Café latte',
      width: const Length.percent(70),
      bold: true,
    ).toJson();
    expect(json, {
      'type': 'text',
      'content': 'Café latte',
      'style': {'width': '70%', 'bold': true},
    });
  });

  test('unset optional node fields are omitted', () {
    expect(Divider().toJson(), {'type': 'divider'});
    expect(Image.base64('AAEC').toJson(), {'type': 'image', 'data': 'AAEC'});
    expect(Qr('x').toJson(), {'type': 'qr', 'data': 'x'});
    expect(Barcode(BarcodeKind.ean13, '123456789012').toJson(), {
      'type': 'barcode',
      'kind': 'ean13',
      'data': '123456789012',
    });
    expect(Cut().toJson(), {'type': 'cut'});
    expect(Drawer().toJson(), {'type': 'drawer'});
    expect(const Row(children: []).toJson(), {'type': 'row'});
    expect(const Spacer().toJson(), {'type': 'spacer'});
    expect(Receipt.root(Text('x')).toJson(), {
      'schema': 1,
      'root': {'type': 'text', 'content': 'x'},
    });
  });

  test('lengths refuse values outside their range', () {
    expect(() => Length.dots(65536), throwsA(isA<AssertionError>()));
    expect(() => Length.percent(101), throwsA(isA<AssertionError>()));
    expect(() => Length.chars(65536), throwsA(isA<AssertionError>()));
    expect(const Length.dots(65535).toJson(), 65535);
    expect(const Length.percent(100).toJson(), '100%');
    expect(const Length.chars(65535).toJson(), '65535ch');
  });

  test('length and enum spellings', () {
    expect(const Length.dots(384).toJson(), 384);
    expect(const Length.chars(12).toJson(), '12ch');
    expect(Justify.spaceBetween.json, 'space-between');
    expect(Dither.floydSteinberg.json, 'floyd-steinberg');
    expect(AlignItems.center.json, 'center');
  });

  test('every enum spelling matches the document schema', () {
    final schema = jsonDecode(
      File('../../crates/slipkit-core/schema/document.schema.json')
          .readAsStringSync(),
    ) as Map<String, Object?>;
    final defs = schema['\$defs'] as Map<String, Object?>;
    final tables = <String, List<String>>{
      'Justify': [for (final v in Justify.values) v.json],
      'AlignItems': [for (final v in AlignItems.values) v.json],
      'TextAlign': [for (final v in TextAlign.values) v.json],
      'Font': [for (final v in Font.values) v.json],
      'Overflow': [for (final v in Overflow.values) v.json],
      'BarcodeKind': [for (final v in BarcodeKind.values) v.json],
      'Ecc': [for (final v in Ecc.values) v.json],
      'Hri': [for (final v in Hri.values) v.json],
      'CutMode': [for (final v in CutMode.values) v.json],
      'Dither': [for (final v in Dither.values) v.json],
    };
    for (final entry in tables.entries) {
      final branches =
          (defs[entry.key] as Map<String, Object?>)['oneOf'] as List;
      final spelled = [
        for (final branch in branches)
          (branch as Map<String, Object?>)['const'],
      ];
      expect(entry.value, spelled, reason: entry.key);
    }
  });

  test('every style field serializes with its json name', () {
    expect(
      Text(
        'x',
        width: const Length.dots(96),
        flexGrow: 1,
        flexShrink: 0,
        alignSelf: AlignItems.end,
        size: (2, 3),
        bold: true,
        underline: true,
        invert: true,
        font: Font.b,
        align: TextAlign.right,
        wrap: false,
        overflow: Overflow.ellipsis,
      ).toJson(),
      {
        'type': 'text',
        'content': 'x',
        'style': {
          'width': 96,
          'flex_grow': 1,
          'flex_shrink': 0,
          'align_self': 'end',
          'size': [2, 3],
          'bold': true,
          'underline': true,
          'invert': true,
          'font': 'b',
          'align': 'right',
          'wrap': false,
          'overflow': 'ellipsis',
        },
      },
    );
    expect(
      Row(
        children: const [Text('x')],
        justify: Justify.spaceEvenly,
        alignItems: AlignItems.stretch,
        gap: const Length.dots(8),
        padding: const Length.chars(1),
      ).toJson(),
      {
        'type': 'row',
        'style': {
          'justify': 'space-evenly',
          'align_items': 'stretch',
          'gap': 8,
          'padding': '1ch',
        },
        'children': [
          {'type': 'text', 'content': 'x'},
        ],
      },
    );
  });

  test('images encode bytes and raw nodes carry base64', () {
    final image = Image(Uint8List.fromList([1, 2, 3])).toJson();
    expect(image['data'], base64Encode([1, 2, 3]));
    final kept = Image.base64('AAEC').toJson();
    expect(kept['data'], 'AAEC');
    final raw = Raw(escpos: Uint8List.fromList([0x1B, 0x40])).toJson();
    expect(raw, {
      'type': 'raw',
      'escpos': base64Encode([0x1B, 0x40]),
    });
    final star = Raw(starprnt: Uint8List.fromList([0x1B, 0x40])).toJson();
    expect(star, {
      'type': 'raw',
      'starprnt': base64Encode([0x1B, 0x40]),
    });
  });
}
