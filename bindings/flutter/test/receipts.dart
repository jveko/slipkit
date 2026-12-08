import 'package:slipkit/src/nodes.dart';

/// The 4 by 4 grayscale PNG the kitchen-sink receipt prints.
const String kitchenSinkImage =
    'iVBORw0KGgoAAAANSUhEUgAAAAQAAAAECAAAAACMmsGiAAAAEk'
    'lEQVR42mNgYPj/nwFMwGgGAE/EB/kuFZD6AAAAAElFTkSuQmCC';

/// The receipt every fixture and encode test compares against.
Receipt kitchenSinkReceipt() => Receipt(const [
  Text('KOPI SENJA', size: (2, 2), bold: true, align: TextAlign.center),
  Divider(fill: '='),
  Row(
    children: [
      Text('Café latte', width: Length.percent(70)),
      Text('56.000', width: Length.chars(12), align: TextAlign.right),
    ],
    justify: Justify.spaceBetween,
  ),
  Row(
    children: [Text('TOTAL'), Spacer(), Text('56.000')],
    justify: Justify.spaceBetween,
    bold: true,
  ),
  Image.base64(
    kitchenSinkImage,
    targetWidth: 256,
    dither: Dither.floydSteinberg,
  ),
  Qr('https://example.com/r/123', module: 6, ecc: Ecc.m),
  Barcode(BarcodeKind.code128, 'ABC-123', height: 80, hri: Hri.below),
  Feed(2),
  Cut(mode: CutMode.partial),
  Drawer(pin: 2),
]);

/// The receipt whose encode report carries the substitution entries.
Receipt substitutionsReceipt() => Receipt(const [
  Text('SUBSTITUTIONS'),
  Barcode(BarcodeKind.code128, 'ABC-1234567890-XYZW', height: 40),
  Cut(mode: CutMode.full),
  Drawer(pin: 2),
]);
