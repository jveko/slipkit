import 'dart:convert';
import 'dart:ffi' as ffi;
import 'dart:typed_data';

import 'package:slipkit/slipkit.dart';
import 'package:slipkit/src/native.dart';
import 'package:test/test.dart';

import 'receipts.dart';

SlipkitException parse(Map<String, Object?> body) =>
    SlipkitException.parse(Uint8List.fromList(utf8.encode(jsonEncode(body))));

/// Matches a typed failure that may not have printed anything.
TypeMatcher<SlipkitException> typed(ErrorKind kind) => isA<SlipkitException>()
    .having((error) => error.kind, 'kind', kind)
    .having((error) => error.printed, 'printed', isNull);

void main() {
  test('a document that is not JSON is invalidJson', () async {
    await expectLater(
      callNative(() => previewDocument('{', 'TM-T88V', null)),
      throwsA(typed(ErrorKind.invalidJson)),
    );
  });

  test('a document from another schema is a schema error', () async {
    await expectLater(
      callNative(
        () => previewDocument(
          jsonEncode({
            'schema': 2,
            'root': {'type': 'column'},
          }),
          'TM-T88V',
          null,
        ),
      ),
      throwsA(typed(ErrorKind.schema)),
    );
  });

  test('a drawer pin outside the pins names its field', () async {
    await expectLater(
      Slipkit.preview(const Receipt.root(Drawer(pin: 3)), profile: 'TM-T88V'),
      throwsA(
        typed(ErrorKind.invalidValue)
            .having((error) => error.path, 'path', 'root.pin'),
      ),
    );
  });

  test('a character the bundled font cannot draw names its text', () async {
    await expectLater(
      Slipkit.preview(const Receipt([Text('漢')]), profile: 'TM-T88V'),
      throwsA(
        typed(ErrorKind.invalidValue)
            .having((error) => error.path, 'path', 'root.children[0].content'),
      ),
    );
  });

  test('a native image is unsupported and names its node', () async {
    await expectLater(
      Slipkit.preview(
        Receipt.root(Image.base64(kitchenSinkImage)),
        profile: 'TM-T88V',
        options: const RenderOptions(mode: RenderMode.native),
      ),
      throwsA(
        typed(ErrorKind.unsupported)
            .having((error) => error.path, 'path', 'root'),
      ),
    );
  });

  test('a page too tall to draw is a render error', () async {
    final receipt = Receipt([for (var i = 0; i < 100; i++) const Feed(255)]);
    await Slipkit.encode(receipt, profile: 'TM-T88V');
    await expectLater(
      Slipkit.preview(receipt, profile: 'TM-T88V'),
      throwsA(typed(ErrorKind.render)),
    );
  });

  test('an unknown profile is a typed error', () async {
    await expectLater(
      Slipkit.preview(kitchenSinkReceipt(), profile: 'NoSuch'),
      throwsA(typed(ErrorKind.unknownProfile)),
    );
  });

  test('a name two profiles share is ambiguous', () async {
    await expectLater(
      Slipkit.preview(kitchenSinkReceipt(), profile: 'RP-F10'),
      throwsA(typed(ErrorKind.ambiguousProfile)),
    );
  });

  test('the parser keeps the transport kind and its printed amount', () {
    final error = parse({
      'kind': 'transport',
      'message': 'x',
      'printed': 'maybe',
    });
    expect(error.kind, ErrorKind.transport);
    expect(error.printed, Printed.maybe);
  });

  test('a null document pointer is invalidInput', () async {
    await expectLater(
      callNative(() => rawPreviewForTest(ffi.nullptr, 1, 'TM-T88V')),
      throwsA(
        typed(ErrorKind.invalidInput)
            .having((error) => error.message, 'message', contains('document')),
      ),
    );
  });

  test('the internal kind parses', () {
    final error = parse({
      'kind': 'internal',
      'message': 'the native library panicked',
    });
    expect(error.kind, ErrorKind.internal);
  });

  test('a kind the package does not know keeps its spelling', () {
    final error = parse({'kind': 'something_new', 'message': 'x'});
    expect(error.kind, ErrorKind.unknown);
    expect(error.rawKind, 'something_new');
  });

  test(
    'a library with another abi version is refused before the body',
    () async {
      var ran = false;
      await expectLater(
        callNativeChecked(() => 2, () {
          ran = true;
          return 0;
        }),
        throwsA(
          typed(ErrorKind.abiMismatch).having(
            (error) => error.message,
            'message',
            allOf(contains('version 2'), contains('expected 1')),
          ),
        ),
      );
      expect(ran, isFalse);
      expect(await callNativeChecked(() => 1, () => 5), 5);
    },
  );

  test('a profile with an unknown protocol is a typed error', () {
    expect(
      () => ProfileInfo.fromJson({
        'id': 'x',
        'name': 'x',
        'vendor': 'x',
        'protocol': 'zpl',
        'aliases': <Object?>[],
      }),
      throwsA(typed(ErrorKind.unknown)),
    );
  });

  test('nesting past the limit names the deep node', () async {
    var node = const Column(children: [Text('x')]);
    for (var level = 0; level < 16; level++) {
      node = Column(children: [node]);
    }
    await expectLater(
      Slipkit.preview(Receipt.root(node), profile: 'TM-T88V'),
      throwsA(
        typed(ErrorKind.invalidValue).having(
          (error) => error.path,
          'path',
          startsWith('root.children[0].children[0]'),
        ),
      ),
    );
  });

  test('a feed inside a row names the row child', () async {
    await expectLater(
      Slipkit.preview(
        const Receipt([
          Row(children: [Feed(1)]),
        ]),
        profile: 'TM-T88V',
      ),
      throwsA(
        typed(ErrorKind.invalidValue)
            .having((error) => error.path, 'path', endsWith('.children[0]')),
      ),
    );
  });
}
