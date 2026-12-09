import 'dart:async';
import 'dart:convert';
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

/// The `slipkit` binary the emulator test starts.
String cliPath() {
  final candidates = <String>[];
  final configured = Platform.environment['SLIPKIT_CLI'];
  if (configured != null && configured.isNotEmpty) {
    candidates.add(configured);
  }
  final target = Platform.environment['CARGO_TARGET_DIR'];
  if (target != null && target.isNotEmpty) {
    candidates.addAll(['$target/debug/slipkit', '$target/release/slipkit']);
  }
  candidates.addAll([
    '../../target/debug/slipkit',
    '../../target/release/slipkit',
  ]);
  for (final path in candidates) {
    if (File(path).existsSync()) {
      return File(path).absolute.path;
    }
  }
  fail(
    'no slipkit binary at ${candidates.join(', ')}; '
    'build it with: cargo build -p slipkit-cli',
  );
}

/// The address the emulator reports on stderr within [bound].
Future<String> listeningAddress(
  Stream<List<int>> stderr, {
  required Duration bound,
}) async {
  final lines = StreamIterator(
    stderr.transform(utf8.decoder).transform(const LineSplitter()),
  );
  final seen = <String>[];
  final deadline = DateTime.now().add(bound);
  try {
    while (DateTime.now().isBefore(deadline)) {
      final remaining = deadline.difference(DateTime.now());
      if (!await lines.moveNext().timeout(remaining)) {
        break;
      }
      seen.add(lines.current);
      if (lines.current.startsWith('listening on ')) {
        return lines.current.substring('listening on '.length);
      }
    }
  } on TimeoutException {
    // The failure below names the lines the emulator wrote.
  } finally {
    await lines.cancel();
  }
  fail('the emulator reported no address, stderr:\n${seen.join('\n')}');
}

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

  test('a print to the emulator matches the preview', () async {
    final cli = cliPath();
    final out = Directory.systemTemp.createTempSync('slipkit-emu-');
    final process = await Process.start(cli, [
      'emu',
      '--port',
      '0',
      '--profile',
      'generic-80mm',
      '--out',
      out.path,
    ]);
    addTearDown(() async {
      process.kill();
      try {
        await process.exitCode.timeout(const Duration(seconds: 10));
      } finally {
        out.deleteSync(recursive: true);
      }
    });
    final address = await listeningAddress(
      process.stderr,
      bound: const Duration(seconds: 30),
    );
    final receipt = kitchenSinkReceipt();
    final printer = await Slipkit.tcp(address, profile: 'generic-80mm');

    await printer.print(receipt);

    final job = File('${out.path}/job-0001.png');
    final deadline = DateTime.now().add(const Duration(seconds: 10));
    while (!job.existsSync() && DateTime.now().isBefore(deadline)) {
      await Future<void>.delayed(const Duration(milliseconds: 20));
    }
    expect(job.existsSync(), isTrue, reason: 'the emulator wrote no job image');
    expect(
      await job.readAsBytes(),
      await Slipkit.preview(receipt, profile: 'generic-80mm'),
    );
  });
}
