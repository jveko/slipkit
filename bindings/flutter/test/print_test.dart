import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:slipkit/slipkit.dart';
import 'package:test/test.dart';

import 'receipts.dart';

/// A printer peer that collects each job it receives.
final class Peer {
  Peer._(this._server);

  final ServerSocket _server;
  final List<Socket> _sockets = [];
  final List<Completer<Uint8List>> _received = [];

  /// Whether a job read to the end of its stream.
  bool peerDone = false;

  /// How many connections the printer opened.
  int connections = 0;

  static Future<Peer> start() async {
    final server = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    final peer = Peer._(server);
    server.listen(peer._accept);
    return peer;
  }

  /// The loopback address with the port the server listens on.
  String get address => '127.0.0.1:${_server.port}';

  void _accept(Socket socket) {
    final chunks = <int>[];
    final done = Completer<Uint8List>();
    _sockets.add(socket);
    _received.add(done);
    connections++;
    socket.listen(
      chunks.addAll,
      onDone: () {
        peerDone = true;
        done.complete(Uint8List.fromList(chunks));
        socket.destroy();
      },
      onError: (Object error) {
        if (!done.isCompleted) {
          done.completeError(error);
        }
        socket.destroy();
      },
      cancelOnError: true,
    );
  }

  /// The bytes of the job on the [index]th connection, in accept order.
  Future<Uint8List> bytesAt(int index) => _received[index].future;

  /// Closes the server and every connection it accepted.
  Future<void> close() async {
    for (final socket in _sockets) {
      socket.destroy();
    }
    await _server.close();
  }
}

Uint8List fixture(String name) =>
    File('test/fixtures/$name.bin').readAsBytesSync();

void main() {
  test(
    'a print sends the encoded bytes and returns the encode report',
    () async {
      final peer = await Peer.start();
      addTearDown(peer.close);
      final receipt = kitchenSinkReceipt();
      final encoded = await Slipkit.encode(receipt, profile: 'generic-80mm');
      final printer = await Slipkit.tcp(peer.address, profile: 'generic-80mm');

      final report = await printer.print(receipt);

      expect(peer.peerDone, isTrue);
      expect(await peer.bytesAt(0), encoded.bytes);
      expect(report.toJson(), encoded.report.toJson());
    },
  );

  test('raster options send the raster bytes the encode call sends', () async {
    final peer = await Peer.start();
    addTearDown(peer.close);
    final receipt = kitchenSinkReceipt();
    final printer = await Slipkit.tcp(
      peer.address,
      profile: 'generic-80mm',
      options: const RenderOptions(mode: RenderMode.raster),
    );

    await printer.print(receipt);

    expect(peer.peerDone, isTrue);
    expect(await peer.bytesAt(0), fixture('receipt.generic-80mm.raster'));
  });

  test('two prints open two connections and send the same bytes', () async {
    final peer = await Peer.start();
    addTearDown(peer.close);
    final receipt = kitchenSinkReceipt();
    final encoded = await Slipkit.encode(receipt, profile: 'generic-80mm');
    final printer = await Slipkit.tcp(peer.address, profile: 'generic-80mm');

    await printer.print(receipt);
    expect(peer.peerDone, isTrue);
    expect(await peer.bytesAt(0), encoded.bytes);

    await printer.print(receipt);
    expect(peer.connections, 2);
    expect(await peer.bytesAt(1), encoded.bytes);
  });

  test('a malformed address builds a printer and fails the print', () async {
    final printer = await Slipkit.tcp('abc', profile: 'TM-T88V');

    await expectLater(
      printer.print(kitchenSinkReceipt()),
      throwsA(
        isA<SlipkitException>()
            .having((error) => error.kind, 'kind', ErrorKind.transport)
            .having((error) => error.printed, 'printed', Printed.nothing),
      ),
    );
  });

  test('a port with nothing listening fails the print', () async {
    final server = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    final address = '127.0.0.1:${server.port}';
    await server.close();
    final printer = await Slipkit.tcp(address, profile: 'generic-80mm');

    await expectLater(
      printer.print(kitchenSinkReceipt()),
      throwsA(
        isA<SlipkitException>()
            .having((error) => error.kind, 'kind', ErrorKind.transport)
            .having((error) => error.printed, 'printed', Printed.nothing),
      ),
    );
  });
}
