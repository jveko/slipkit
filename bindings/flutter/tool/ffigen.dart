import 'dart:io';

import 'package:ffigen/ffigen.dart';
import 'package:path/path.dart' as path;

Future<void> main(List<String> args) async {
  final packageRoot = Platform.script.resolve('../');
  final repoRoot = packageRoot.resolve('../..');
  final out =
      _outputPath(args) ?? packageRoot.resolve('lib/src/bindings.g.dart');
  final generator = FfiGenerator(
    input: Input(
      entryPoints: [repoRoot.resolve('crates/slipkit-ffi/include/slipkit.h')],
    ),
    visitors: [Visitor(func: (node) => node.isIncluded = true)],
    output: Output(dart: DartOutput(path: out)),
  );
  await generator.generate(libclangDylib: _libclang());
}

/// Reads `--output <path>` from the arguments, or returns null.
Uri? _outputPath(List<String> args) {
  for (var i = 0; i < args.length; i++) {
    if (args[i] != '--output') continue;
    if (i + 1 == args.length) {
      throw ArgumentError.value(args, 'args', '--output needs a path');
    }
    return Uri.file(args[i + 1]);
  }
  return null;
}

/// The directories searched for a libclang to generate against.
const _libraryDirs = [
  '/usr/lib',
  '/usr/lib/x86_64-linux-gnu',
  '/usr/local/lib',
  '/Library/Developer/CommandLineTools/usr/lib',
  r'C:\Program Files\LLVM\bin',
];

final _versionedLibclang = RegExp(r'^libclang-(\d+)\.so\.1$');
final _versionedLlvm = RegExp(r'^llvm-(\d+)$');

/// The library to load, or null so ffigen's own discovery runs.
///
/// `LIBCLANG_PATH` wins, then the highest-versioned libclang under a usual
/// location, then a plain `libclang.so`.
Uri? _libclang() {
  final configured = Platform.environment['LIBCLANG_PATH'];
  if (configured != null && configured.isNotEmpty) {
    return Uri.file(configured);
  }
  final found = libclangIn(_libraryDirs);
  return found == null ? null : Uri.file(found);
}

/// The libclang to load from [dirs], or null when they hold none.
///
/// A file named `libclang-<n>.so.1` and a folder named
/// `llvm-<n>/lib/libclang.so` both count as versioned, and the highest
/// version wins. A plain `libclang.so` is the fallback. The tests call this
/// on a temporary tree, so the selection is pinned without a real LLVM.
String? libclangIn(List<String> dirs) {
  final versioned = <(int, String)>[];
  for (final dir in dirs) {
    for (final entry in _entries(dir)) {
      final name = path.basename(entry.path);
      if (entry is File) {
        final match = _versionedLibclang.firstMatch(name);
        if (match != null) {
          versioned.add((int.parse(match[1]!), entry.path));
        }
      } else if (entry is Directory) {
        final match = _versionedLlvm.firstMatch(name);
        if (match == null) continue;
        final library = path.join(dir, name, 'lib', 'libclang.so');
        if (File(library).existsSync()) {
          versioned.add((int.parse(match[1]!), library));
        }
      }
    }
  }
  if (versioned.isNotEmpty) {
    versioned.sort((a, b) => a.$1.compareTo(b.$1));
    return versioned.last.$2;
  }

  for (final dir in dirs) {
    final library = path.join(dir, 'libclang.so');
    if (File(library).existsSync()) return library;
  }
  return null;
}

/// The entries of [dir], or none when it does not exist.
List<FileSystemEntity> _entries(String dir) {
  final directory = Directory(dir);
  if (!directory.existsSync()) return const [];
  return directory.listSync(followLinks: true);
}
