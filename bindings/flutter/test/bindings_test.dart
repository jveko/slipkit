import 'dart:io';

import 'package:slipkit/src/bindings.g.dart';
import 'package:slipkit/src/native.dart';
import 'package:test/test.dart';

import '../tool/ffigen.dart';

void main() {
  test('the committed bindings match a fresh run', () async {
    final committed = File('lib/src/bindings.g.dart').readAsStringSync();
    final fresh = Directory.systemTemp.createTempSync('ffigen');
    addTearDown(() => fresh.deleteSync(recursive: true));
    final out = '${fresh.path}/bindings.g.dart';
    final run = await Process.run(Platform.resolvedExecutable, [
      'run',
      'tool/ffigen.dart',
      '--output',
      out,
    ]);
    expect(
      run.exitCode,
      0,
      reason:
          'ffigen needs LLVM libclang; set LIBCLANG_PATH. '
          '${run.stdout}${run.stderr}',
    );
    expect(File(out).readAsStringSync(), committed);
  });

  test('the built library reports its abi version', () {
    expect(slipkit_abi_version(), 1);
  });

  test('the abi version matches the header', () {
    final header = File('../../crates/slipkit-ffi/include/slipkit.h')
        .readAsStringSync();
    final define = RegExp(r'#define SLIPKIT_ABI_VERSION (\d+)')
        .firstMatch(header);
    expect(define, isNotNull, reason: 'the header declares no ABI version');
    expect(int.parse(define!.group(1)!), slipkitAbiVersion);
  });

  test('only the binding files name a native export', () {
    const allowed = {'lib/src/native.dart', 'lib/src/bindings.g.dart'};
    const symbols = [
      'slipkit_abi_version',
      'slipkit_preview',
      'slipkit_encode',
      'slipkit_print_tcp',
      'slipkit_profiles',
      'slipkit_result_',
    ];
    final offenders = <String>[];
    for (final entity in Directory('lib').listSync(recursive: true)) {
      if (entity is! File) {
        continue;
      }
      final path = entity.path.replaceAll(r'\', '/');
      if (allowed.contains(path)) {
        continue;
      }
      final text = entity.readAsStringSync();
      for (final symbol in symbols) {
        if (text.contains(symbol)) {
          offenders.add('$path names $symbol');
        }
      }
    }
    expect(offenders, isEmpty);
  });

  group('the generator picks its libclang', () {
    late Directory root;

    setUp(() {
      root = Directory.systemTemp.createTempSync('libclang');
      addTearDown(() => root.deleteSync(recursive: true));
    });

    test('the highest version wins', () {
      File('${root.path}/libclang-3.so.1').createSync();
      File('${root.path}/libclang-20.so.1').createSync();
      Directory('${root.path}/other').createSync();
      expect(libclangIn([root.path]), '${root.path}/libclang-20.so.1');
    });

    test('an llvm folder counts as a version', () {
      Directory('${root.path}/llvm-7/lib').createSync(recursive: true);
      File('${root.path}/llvm-7/lib/libclang.so').createSync();
      expect(libclangIn([root.path]), '${root.path}/llvm-7/lib/libclang.so');
    });

    test('a versioned library wins over libclang.so', () {
      File('${root.path}/libclang-2.so.1').createSync();
      File('${root.path}/libclang.so').createSync();
      expect(libclangIn([root.path]), '${root.path}/libclang-2.so.1');
    });

    test('a plain libclang.so is the fallback', () {
      File('${root.path}/libclang.so').createSync();
      expect(libclangIn([root.path]), '${root.path}/libclang.so');
    });

    test('an llvm folder without its library is skipped', () {
      Directory('${root.path}/llvm-9').createSync();
      File('${root.path}/libclang.so').createSync();
      expect(libclangIn([root.path]), '${root.path}/libclang.so');
    });

    test('a missing library is null', () {
      expect(libclangIn(['${root.path}/missing']), isNull);
    });

    test('--output without a path fails', () async {
      final run = await Process.run(Platform.resolvedExecutable, [
        'run',
        'tool/ffigen.dart',
        '--output',
      ]);
      expect(run.exitCode, isNot(0));
      expect('${run.stdout}${run.stderr}', contains('--output needs a path'));
    });

    test('a LIBCLANG_PATH that names nothing fails', () async {
      final missing = '${root.path}/libclang.so';
      final run = await Process.run(
        Platform.resolvedExecutable,
        ['run', 'tool/ffigen.dart'],
        environment: {'LIBCLANG_PATH': missing},
      );
      expect(run.exitCode, isNot(0));
      expect('${run.stdout}${run.stderr}', contains(missing));
    });
  });
}
