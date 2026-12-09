# slipkit

Receipt printers for Dart and Flutter.

The package builds a receipt as a tree of nodes and hands it to the slipkit
native library. The library lowers the document for a printer profile and
returns printer bytes, a PNG preview, the list of bundled profiles, or sends the
whole job to a printer over TCP. Profiles, lowering, drawing and transport come
from the library. The package turns the receipt into JSON, moves strings and
bytes across a C ABI, and parses the results into Dart objects. Every call
checks the ABI version of the loaded library before it runs.

## Requirements

- Dart 3.14 or later, or Flutter with a Dart of that version.
- `rustup` on `PATH`. The package builds the native library from source on the
  first build, through a build hook that runs `cargo` inside the toolchain the
  crate pins.
- `cargo` on `PATH`.
- About 1.5 GB of free space, once. The toolchain file next to the crate lists
  the targets of every supported platform, and the first build installs them
  with the toolchain.

No other setup is needed. The hook builds the library into the package's
`.dart_tool` folder, so a checkout builds once and rebuilds after the crate
changes.

## Install

The package is not on pub.dev. Depend on it by path:

```yaml
dependencies:
  slipkit:
    path: ../slipkit/bindings/flutter
```

Once it is on pub.dev, `flutter pub add slipkit` adds the same dependency to a
Flutter app, and `dart pub add slipkit` to a plain Dart project.

## Example

The receipt below prints a shop name, a divider, two columns with a percent
width and a character width, a total, a feed and a cut. The `printReceipt`
function lists the bundled profiles, draws a preview, encodes the same receipt,
and prints it to the printer at the address. The app shows the flow behind a
button and reports a failure through the typed exception.

```dart
import 'dart:io';

import 'package:material_ui/material_ui.dart';
import 'package:slipkit/slipkit.dart' as sk;

const sk.Receipt receipt = sk.Receipt([
  sk.Text('KOPI SENJA', size: (2, 2), bold: true, align: sk.TextAlign.center),
  sk.Divider(fill: '='),
  sk.Row(
    children: [
      sk.Text('Café latte', width: sk.Length.percent(70)),
      sk.Text('56.000', width: sk.Length.chars(12), align: sk.TextAlign.right),
    ],
    justify: sk.Justify.spaceBetween,
  ),
  sk.Text('TOTAL 56.000', bold: true, align: sk.TextAlign.right),
  sk.Feed(2),
  sk.Cut(),
]);

Future<void> printReceipt(String address) async {
  final profiles = await sk.Slipkit.profiles();
  stdout.writeln('${profiles.length} profiles, first ${profiles.first.id}');

  final png = await sk.Slipkit.preview(receipt, profile: 'TM-T88V');
  await File('receipt.png').writeAsBytes(png);

  final encoded = await sk.Slipkit.encode(receipt, profile: 'TM-T88V');
  await File('receipt.bin').writeAsBytes(encoded.bytes);
  stdout.writeln(
    '${encoded.bytes.length} bytes, '
    '${encoded.report.rasterBands.length} raster bands',
  );

  final printer = await sk.Slipkit.tcp(address, profile: 'TM-T88V');
  final report = await printer.print(receipt);
  stdout.writeln('printed, ${report.substitutions.length} substitutions');
}

void main() => runApp(const ReceiptApp());

class ReceiptApp extends StatelessWidget {
  const ReceiptApp({super.key});

  @override
  Widget build(BuildContext context) => MaterialApp(
    home: Scaffold(
      appBar: AppBar(title: const Text('Receipt printer')),
      body: Center(
        child: OutlinedButton(
          onPressed: () async {
            try {
              await printReceipt('127.0.0.1:9100');
            } on sk.SlipkitException catch (error) {
              stdout.writeln('${error.kind.json}: ${error.message}');
            }
          },
          child: const Text('Print'),
        ),
      ),
    ),
  );
}
```

The `profile` argument takes a bundled name, which the library resolves by id,
model name, alias or vendor prefix (`TM-T88V`, `Epson TM-T88V`,
`generic-80mm`), or a full profile JSON object. `Slipkit.profiles()` returns the
same names with their vendor, protocol and aliases, so an app can offer a
picker.

`Slipkit.preview` draws the receipt at the printable width of the profile's
paper and the full height of the job. `Slipkit.encode` returns the printer bytes
together with the report of what lowering did. `Slipkit.tcp` builds a printer
value and reads no address, so a bad address fails `print`, not the call that
builds it. Each `print` opens its own connection and sends the whole job, so one
printer value serves any number of receipts in a row.

## Options

`RenderOptions` changes how the library lowers a document. A call without
options uses the library's defaults.

```dart
import 'dart:io';

import 'package:slipkit/slipkit.dart' as sk;

Future<void> encodeRaster(sk.Receipt receipt) async {
  const options = sk.RenderOptions(
    mode: sk.RenderMode.raster,
    cutFeedLines: 4,
  );
  final encoded = await sk.Slipkit.encode(
    receipt,
    profile: 'TSP100IV',
    options: options,
  );
  stdout.writeln('${encoded.bytes.length} bytes');
}
```

- `mode`: `RenderMode.auto` prints each band with the profile's own commands
  where the profile can and draws the rest. `RenderMode.native` prints every
  content band with the profile's commands and fails with `unsupported` when the
  profile cannot print one. `RenderMode.raster` draws every content band and
  prints it as an image.
- `cutFeedLines`: blank lines printed before a cut. The default is null, which
  uses the profile's own feed.
- `drawerOnMs` and `drawerOffMs`: how long a cash drawer pin is held on and how
  long it stays off between pulses. The defaults are 100 ms and 500 ms.

`preview` accepts the same options, so a preview can show what a raster job
prints.

## Errors

Every failure is a `sk.SlipkitException`. Match on `kind`, never on `message`,
because the message is human-readable text that can change between versions. The
one failure that is not a `SlipkitException` is a library that never loads: the
VM resolves the code asset before any package code runs, so a failed build hook
or an unsupported platform fails with the VM's own error, not with a package
error.

| Kind | ABI value | When it appears |
| --- | --- | --- |
| `invalidInput` | `invalid_input` | An argument does not match the ABI, such as a null buffer. |
| `invalidJson` | `invalid_json` | The document or the options are not valid JSON for their type. |
| `schema` | `schema` | The document does not match the document schema. |
| `invalidValue` | `invalid_value` | A value is out of range or not supported, such as a drawer pin of 9. `path` names the node. |
| `render` | `render` | The document cannot be drawn. |
| `unsupported` | `unsupported` | The profile cannot print part of the document. `path` names the node. |
| `unknownProfile` | `unknown_profile` | No bundled profile matches the name. |
| `ambiguousProfile` | `ambiguous_profile` | The name matches more than one bundled profile. |
| `transport` | `transport` | The job could not reach the printer or stay connected to it. |
| `internal` | `internal` | The library reports a defect. |
| `unknown` | none | The library reported a kind this package does not know. `rawKind` keeps the spelling. |
| `abiMismatch` | none | The loaded library speaks a different ABI version. |

The first ten rows are the library's own kinds. `unknown` and `abiMismatch`
come from the package: the first keeps a library newer than the package working
for kinds it does not describe, and the second refuses a library that speaks a
different ABI version before any call runs.

`printed` appears on errors from a print and nowhere else. It answers how much of
the job may have reached the printer: `Printed.nothing` means no byte of it can
have arrived, and `Printed.maybe` means a retry can print a second receipt.
Every other error has `printed` set to null.

The package never retries. A print that fails as `transport` with
`Printed.nothing` can be sent again. A print that fails with `Printed.maybe`, or
a lost connection in the middle of a job, may already be on paper, so a retry
needs a decision from the caller.

```dart
try {
  await printer.print(receipt);
} on sk.SlipkitException catch (error) {
  switch (error.kind) {
    case sk.ErrorKind.unknownProfile:
      stdout.writeln('No such profile: ${error.message}');
    case sk.ErrorKind.transport when error.printed == sk.Printed.nothing:
      stdout.writeln('The printer was not reached, safe to try again');
    default:
      stdout.writeln('${error.kind.json} at ${error.path}: ${error.message}');
  }
}
```

## Threading and time

Every call runs on its own isolate, so the calling isolate keeps drawing frames
and handling input while the library works. The package starts an isolate per
call, runs the native call there, copies the outputs into Dart values, frees the
native result, and returns typed objects. The receipt and the options become
JSON on the caller's isolate, and the rest of the work runs on the isolate the
package starts per call.

A preview pays about 3 ms to build the painter for the bundled font when the
thread it lands on has none, and an encode pays it only when a band is drawn as
a raster image. The painter is built once per OS thread, and isolates run on a
thread pool, so a call may or may not pay it. It is small enough to ignore for a
single receipt and worth knowing when many receipts are rendered in a row.

A print waits for the printer to take the job. The transport allows 10 s to
connect, 30 s for a send that stalls, and 5 s to drain, so a print can take up
to about 45 s. Size a progress indicator for that wait, and keep the print off
any path that must settle a frame.

## Platforms

| Platform | Build command | Toolchain targets | Where Flutter places the library |
| --- | --- | --- | --- |
| Linux | `flutter build linux` | `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` | `build/linux/<arch>/release/bundle/lib/libslipkit_ffi.so` |
| Android | `flutter build apk` | `aarch64-linux-android`, `armv7-linux-androideabi`, `x86_64-linux-android` | `lib/<abi>/libslipkit_ffi.so` inside the APK |
| iOS | `flutter build ios` | `aarch64-apple-ios`, `aarch64-apple-ios-sim`, `x86_64-apple-ios` | `Runner.app/Frameworks/slipkit_ffi.framework/slipkit_ffi` |
| macOS | `flutter build macos` | `aarch64-apple-darwin`, `x86_64-apple-darwin` | `Contents/Frameworks/slipkit_ffi.framework/slipkit_ffi` inside the app |
| Windows | `flutter build windows` | `x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc` | `slipkit_ffi.dll` next to the app's `.exe` |

Linux is built and tested on x86_64. Android, iOS, macOS and Windows are
documented from their toolchain targets, not built for this package. Web and
visionOS are unsupported: the package loads a native library through a code
asset, and the toolchain file has no target for either platform.

Android needs the Android SDK and NDK, which the hook reads through their usual
environment variables (`ANDROID_HOME` and the `ANDROID_NDK*` variables). iOS and
macOS builds need an Apple host with Xcode. Windows builds need a Windows host
with Visual Studio C++ tools and the MSVC target.

## Development

The package lives in `bindings/flutter` and has its tests in `test`. Three
recipes cover it, all run from the repository root:

```bash
just flutter-fixtures
just flutter-check
just flutter-example
```

- `just flutter-fixtures` regenerates the fixtures in `test/fixtures` from the
  Rust builder, so the same document, bytes, report and preview are tested from
  both sides.
- `just flutter-check` builds the slipkit command line tool, resolves the
  dependencies, checks the formatting, analyzes `lib`, `test`, `tool` and
  `hook`, and runs the package tests with `SLIPKIT_CLI` pointing at the tool.
- `just flutter-example` resolves, analyzes, tests and builds the app in
  `example` for Linux.

Plain `dart test` works without Flutter, but it needs three native pieces:

- LLVM's libclang. One test regenerates the bindings and compares them with the
  committed file, so it runs ffigen. When libclang is not in one of the usual
  places, set `LIBCLANG_PATH` to the path to the libclang library file. A missing
  library fails the test with a message that names `LIBCLANG_PATH`. The test
  never skips.
- `rustup` with `cargo`. Regenerating the bindings runs the build hook first, so
  the native library is compiled before ffigen reads the header.
- The `slipkit` command line tool. The emulator test prints to a real emulator,
  so it starts the tool and needs the binary. Build it with
  `cargo build -p slipkit-cli`, or set `SLIPKIT_CLI` to the binary.
  `just flutter-check` builds it and passes it in `SLIPKIT_CLI`.

## The printer emulator

The slipkit command line tool can act as a printer. Build it once, then start
it:

```bash
cargo build -p slipkit-cli
./target/debug/slipkit emu --port 9100 --profile generic-80mm
```

It listens on `127.0.0.1:9100`, draws every job it receives as a PNG under
`emu-out`, and answers ESC/POS status queries. Point `Slipkit.tcp` at
`127.0.0.1:9100` to exercise the full print path without paper, and compare the
image it writes with the preview for the same receipt.

## Publishing

The package refers to the native crate by a path outside its own folder, which a
published archive cannot do. Publishing needs the crate vendored into the archive
or published as its own package. It also needs a decision about the target list:
the toolchain file lists every platform's target, so a consumer on one platform
downloads the standard library for all of them on the first build. The package
stays a path dependency while those decisions are open.
