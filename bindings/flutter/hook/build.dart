import 'package:hooks/hooks.dart';
import 'package:native_toolchain_rust/native_toolchain_rust.dart';
import 'package:path/path.dart' as path;

void main(List<String> args) async {
  await build(args, (input, output) async {
    await RustBuilder(
      assetName: 'src/bindings.g.dart',
      cratePath: path.join(
        input.packageRoot.toFilePath(),
        '..',
        '..',
        'crates',
        'slipkit-ffi',
      ),
      extraCargoEnvironmentVariables: {
        'CARGO_TARGET_DIR': path.join(
          input.packageRoot.toFilePath(),
          '.dart_tool',
          'cargo',
        ),
      },
    ).run(input: input, output: output);
  });
}
