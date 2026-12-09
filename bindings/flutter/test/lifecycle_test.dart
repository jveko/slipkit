import 'dart:convert';
import 'dart:io';
import 'dart:isolate';

import 'package:slipkit/slipkit.dart';
import 'package:slipkit/src/native.dart';
import 'package:test/test.dart';

import 'receipts.dart';

void main() {
  final base = debugResultsAllocated;
  var earlier = 0;

  test('a body that makes no native call moves no counter', () async {
    final allocated = debugResultsAllocated;
    final freed = debugResultsFreed;
    final boom = StateError('boom');

    await expectLater(
      callNativeChecked(() => 1, () => throw boom),
      throwsA(isA<StateError>()),
    );

    expect(debugResultsAllocated, allocated);
    expect(debugResultsFreed, freed);
  });

  test('a body that throws is rethrown after a native call', () async {
    final allocated = debugResultsAllocated;
    final freed = debugResultsFreed;
    final document = jsonEncode(kitchenSinkReceipt().toJson());
    final boom = StateError('boom');
    Object? caught;
    try {
      await callNativeChecked(() => 1, () {
        encodeDocument(document, 'TM-T88V', null);
        throw boom;
      });
    } catch (error) {
      caught = error;
    }
    earlier += 1;
    expect(caught, isA<StateError>());
    expect(caught, isNot(isA<RemoteError>()));
    expect(caught, isNot(isA<SlipkitException>()));
    expect((caught as StateError).message, 'boom');
    expect(debugResultsAllocated, allocated + 1);
    expect(debugResultsFreed, freed + 1);
  });

  test('encode moves both counters for a success and a failure', () async {
    final receipt = kitchenSinkReceipt();
    var allocated = debugResultsAllocated;
    var freed = debugResultsFreed;

    await Slipkit.encode(receipt, profile: 'TM-T88V');
    earlier += 1;
    expect(debugResultsAllocated, allocated + 1);
    expect(debugResultsFreed, freed + 1);

    allocated = debugResultsAllocated;
    freed = debugResultsFreed;
    await expectLater(
      Slipkit.encode(receipt, profile: 'no-such-profile'),
      throwsA(isA<SlipkitException>()),
    );
    earlier += 1;
    expect(debugResultsAllocated, allocated + 1);
    expect(debugResultsFreed, freed + 1);
  });

  test('preview moves both counters for a success and a failure', () async {
    final receipt = kitchenSinkReceipt();
    var allocated = debugResultsAllocated;
    var freed = debugResultsFreed;

    await Slipkit.preview(receipt, profile: 'TM-T88V');
    earlier += 1;
    expect(debugResultsAllocated, allocated + 1);
    expect(debugResultsFreed, freed + 1);

    allocated = debugResultsAllocated;
    freed = debugResultsFreed;
    await expectLater(
      Slipkit.preview(receipt, profile: 'no-such-profile'),
      throwsA(isA<SlipkitException>()),
    );
    earlier += 1;
    expect(debugResultsAllocated, allocated + 1);
    expect(debugResultsFreed, freed + 1);
  });

  test('profiles moves both counters', () async {
    final allocated = debugResultsAllocated;
    final freed = debugResultsFreed;

    final profiles = await Slipkit.profiles();
    earlier += 1;
    expect(profiles, isNotEmpty);
    expect(debugResultsAllocated, allocated + 1);
    expect(debugResultsFreed, freed + 1);
  });

  test('print moves both counters for a success and a failure', () async {
    final sockets = <Socket>[];
    final server = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() async {
      for (final socket in sockets) {
        socket.destroy();
      }
      await server.close();
    });
    server.listen((socket) {
      sockets.add(socket);
      socket.listen((_) {}, onDone: socket.destroy);
    });
    final receipt = kitchenSinkReceipt();
    final printer = await Slipkit.tcp(
      '127.0.0.1:${server.port}',
      profile: 'generic-80mm',
    );

    var allocated = debugResultsAllocated;
    var freed = debugResultsFreed;
    await printer.print(receipt);
    earlier += 1;
    expect(debugResultsAllocated, allocated + 1);
    expect(debugResultsFreed, freed + 1);

    allocated = debugResultsAllocated;
    freed = debugResultsFreed;
    final badPrinter = await Slipkit.tcp('abc', profile: 'TM-T88V');
    expect(debugResultsAllocated, allocated);
    expect(debugResultsFreed, freed);
    await expectLater(
      badPrinter.print(receipt),
      throwsA(
        isA<SlipkitException>().having(
          (error) => error.kind,
          'kind',
          ErrorKind.transport,
        ),
      ),
    );
    earlier += 1;
    expect(debugResultsAllocated, allocated + 1);
    expect(debugResultsFreed, freed + 1);
  });

  test('200 calls balance the counters', () async {
    final document = jsonEncode(const Receipt([]).toJson());
    for (var index = 0; index < 200; index++) {
      final body = index.isEven ? document : '{';
      await expectLater(
        callNative(() => encodeDocument(body, 'TM-T88V', null)),
        index.isEven ? completes : throwsA(isA<SlipkitException>()),
      );
    }
    expect(debugResultsAllocated, debugResultsFreed);
    expect(debugResultsAllocated, base + earlier + 200);
  });
}
