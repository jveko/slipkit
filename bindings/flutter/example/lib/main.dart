import 'dart:io';
import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';
import 'package:slipkit/slipkit.dart' as sk;

/// The 4 by 4 grayscale PNG the receipt prints as its mark.
const String _mark =
    'iVBORw0KGgoAAAANSUhEUgAAAAQAAAAECAAAAACMmsGiAAAAEk'
    'lEQVR42mNgYPj/nwFMwGgGAE/EB/kuFZD6AAAAAElFTkSuQmCC';

/// The receipt the app previews and prints.
///
/// It carries every node kind the package builds: styled text, a divider, rows
/// with percent and character widths, a spacer, an image, a QR code, a barcode,
/// a feed, a cut and a drawer pulse.
const sk.Receipt _receipt = sk.Receipt([
  sk.Text('KOPI SENJA', size: (2, 2), bold: true, align: sk.TextAlign.center),
  sk.Divider(fill: '='),
  sk.Row(
    children: [
      sk.Text('Café latte', width: sk.Length.percent(70)),
      sk.Text('56.000', width: sk.Length.chars(12), align: sk.TextAlign.right),
    ],
    justify: sk.Justify.spaceBetween,
  ),
  sk.Row(
    children: [sk.Text('TOTAL'), sk.Spacer(), sk.Text('56.000')],
    justify: sk.Justify.spaceBetween,
    bold: true,
  ),
  sk.Image.base64(_mark, targetWidth: 256, dither: sk.Dither.floydSteinberg),
  sk.Qr('https://example.com/r/123', module: 6, ecc: sk.Ecc.m),
  sk.Barcode(sk.BarcodeKind.code128, 'ABC-123', height: 80, hri: sk.Hri.below),
  sk.Feed(2),
  sk.Cut(mode: sk.CutMode.partial),
  sk.Drawer(pin: 2),
]);

void main() {
  runApp(const SlipkitExampleApp());
}

/// The example window.
///
/// It draws [_receipt] as a PNG when it starts and prints the same receipt to
/// the address in the form on request.
final class SlipkitExampleApp extends StatelessWidget {
  /// Builds the app.
  const SlipkitExampleApp({super.key});

  @override
  Widget build(BuildContext context) => MaterialApp(
    title: 'slipkit example',
    theme: ThemeData(colorSchemeSeed: const Color(0xFF7B4B2A)),
    home: const _ReceiptPage(),
  );
}

/// The receipt preview and the print form.
final class _ReceiptPage extends StatefulWidget {
  const _ReceiptPage();

  @override
  State<_ReceiptPage> createState() => _ReceiptPageState();
}

class _ReceiptPageState extends State<_ReceiptPage> {
  final TextEditingController _address = TextEditingController(
    text: '127.0.0.1:9100',
  );
  Uint8List? _png;
  String _message = 'Rendering the preview.';
  bool _busy = false;

  @override
  void initState() {
    super.initState();
    _preview();
  }

  @override
  void dispose() {
    _address.dispose();
    super.dispose();
  }

  /// Draws the receipt and writes the preview size to stdout.
  Future<void> _preview() async {
    try {
      final png = await sk.Slipkit.preview(_receipt, profile: 'TM-T88V');
      if (!mounted) {
        return;
      }
      setState(() {
        _png = png;
        _message = 'Preview ready.';
      });
      stdout.writeln('preview ready: ${png.length} bytes');
    } on sk.SlipkitException catch (error) {
      if (!mounted) {
        return;
      }
      setState(() {
        _message = 'Preview failed: ${error.kind.json}: ${error.message}';
      });
    }
  }

  /// Sends the receipt to the printer at the address in the form.
  Future<void> _print() async {
    setState(() {
      _busy = true;
      _message = 'Printing to ${_address.text}.';
    });
    try {
      final printer = await sk.Slipkit.tcp(_address.text, profile: 'TM-T88V');
      final report = await printer.print(_receipt);
      if (!mounted) {
        return;
      }
      setState(() {
        _message =
            'Printed ${report.rasterBands.length} raster bands, '
            '${report.substitutions.length} substitutions and '
            '${report.rawCommands.length} raw commands.';
      });
    } on sk.SlipkitException catch (error) {
      if (!mounted) {
        return;
      }
      setState(() {
        _message =
            'Print failed: ${error.kind.json}: ${error.message} '
            '(printed: ${error.printed?.json ?? 'unknown'}).';
      });
    } finally {
      if (mounted) {
        setState(() => _busy = false);
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final png = _png;
    return Scaffold(
      appBar: AppBar(title: const Text('slipkit example')),
      body: Padding(
        padding: const EdgeInsets.all(24),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Expanded(
              flex: 3,
              child: DecoratedBox(
                decoration: BoxDecoration(
                  border: Border.all(color: theme.colorScheme.outlineVariant),
                  borderRadius: BorderRadius.circular(8),
                ),
                child: SizedBox.expand(
                  child: png == null
                      ? const Center(child: CircularProgressIndicator())
                      : SingleChildScrollView(
                          padding: const EdgeInsets.all(16),
                          child: Image.memory(png, fit: BoxFit.contain),
                        ),
                ),
              ),
            ),
            const SizedBox(width: 24),
            Expanded(
              flex: 2,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Text('Printer profile', style: theme.textTheme.labelLarge),
                  const SizedBox(height: 4),
                  const Text('TM-T88V'),
                  const SizedBox(height: 24),
                  TextField(
                    controller: _address,
                    decoration: const InputDecoration(
                      labelText: 'Printer address',
                      border: OutlineInputBorder(),
                    ),
                    onSubmitted: (_) {
                      if (!_busy) {
                        _print();
                      }
                    },
                  ),
                  const SizedBox(height: 12),
                  FilledButton(
                    onPressed: _busy ? null : _print,
                    child: Text(_busy ? 'Printing' : 'Print'),
                  ),
                  const SizedBox(height: 24),
                  Text(_message),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
