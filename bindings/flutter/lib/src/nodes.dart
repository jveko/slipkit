import 'dart:convert';
import 'dart:typed_data';

/// A distance on paper.
///
/// In JSON it is a number of dots ([Length.dots]), a percentage of the parent
/// ([Length.percent]) or a number of character cells ([Length.chars]).
sealed class Length {
  const Length();

  /// A distance in printer dots.
  const factory Length.dots(int dots) = _Dots;

  /// A percentage of the parent's width.
  const factory Length.percent(int percent) = _Percent;

  /// A distance in character cells of the current font.
  const factory Length.chars(int chars) = _Chars;

  /// The JSON value, a number of dots or a string with a unit.
  Object toJson();
}

final class _Dots extends Length {
  const _Dots(this.dots)
    : assert(dots >= 0 && dots <= 65535, 'dots must be 0 to 65535, got $dots');

  final int dots;

  @override
  Object toJson() => dots;
}

final class _Percent extends Length {
  const _Percent(this.percent)
    : assert(
        percent >= 0 && percent <= 100,
        'percent must be 0 to 100, got $percent',
      );

  final int percent;

  @override
  Object toJson() => '$percent%';
}

final class _Chars extends Length {
  const _Chars(this.chars)
    : assert(
        chars >= 0 && chars <= 65535,
        'chars must be 0 to 65535, got $chars',
      );

  final int chars;

  @override
  Object toJson() => '${chars}ch';
}

/// Distribution of children along a container's main axis.
enum Justify {
  /// Packed at the start.
  start('start'),

  /// Packed at the end.
  end('end'),

  /// Packed in the middle.
  center('center'),

  /// First and last at the edges, equal space between.
  spaceBetween('space-between'),

  /// Equal space around each child.
  spaceAround('space-around'),

  /// Equal space between and at the edges.
  spaceEvenly('space-evenly');

  const Justify(this.json);

  /// The spelling in the JSON document.
  final String json;
}

/// Alignment on a container's cross axis.
enum AlignItems {
  /// Aligned to the start edge.
  start('start'),

  /// Aligned to the end edge.
  end('end'),

  /// Centered.
  center('center'),

  /// Stretched to fill.
  stretch('stretch');

  const AlignItems(this.json);

  /// The spelling in the JSON document.
  final String json;
}

/// Horizontal alignment of text.
enum TextAlign {
  /// Left-aligned.
  left('left'),

  /// Centered.
  center('center'),

  /// Right-aligned.
  right('right');

  const TextAlign(this.json);

  /// The spelling in the JSON document.
  final String json;
}

/// Printer font.
enum Font {
  /// The printer's standard font.
  a('a'),

  /// The printer's condensed font.
  b('b');

  const Font(this.json);

  /// The spelling in the JSON document.
  final String json;
}

/// What happens to a text line wider than its box.
enum Overflow {
  /// Long text wraps onto more lines.
  wrap('wrap'),

  /// Each paragraph stays on one line and is cut at the box edge.
  clip('clip'),

  /// Each paragraph stays on one line and ends with three periods.
  ellipsis('ellipsis');

  const Overflow(this.json);

  /// The spelling in the JSON document.
  final String json;
}

/// Barcode symbology.
enum BarcodeKind {
  /// Code 128.
  code128('code128'),

  /// EAN-13.
  ean13('ean13'),

  /// EAN-8.
  ean8('ean8'),

  /// UPC-A.
  upca('upca'),

  /// Code 39.
  code39('code39'),

  /// Interleaved 2 of 5.
  itf('itf');

  const BarcodeKind(this.json);

  /// The spelling in the JSON document.
  final String json;
}

/// QR code error correction level.
enum Ecc {
  /// Recovers about 7 percent damage.
  l('l'),

  /// Recovers about 15 percent damage.
  m('m'),

  /// Recovers about 25 percent damage.
  q('q'),

  /// Recovers about 30 percent damage.
  h('h');

  const Ecc(this.json);

  /// The spelling in the JSON document.
  final String json;
}

/// Position of a barcode's human-readable text.
enum Hri {
  /// No text.
  none('none'),

  /// Above the bars.
  above('above'),

  /// Below the bars.
  below('below'),

  /// Above and below the bars.
  both('both');

  const Hri(this.json);

  /// The spelling in the JSON document.
  final String json;
}

/// Paper cut style.
enum CutMode {
  /// Cuts all the way through.
  full('full'),

  /// Leaves a small tab so the receipt does not fall.
  partial('partial');

  const CutMode(this.json);

  /// The spelling in the JSON document.
  final String json;
}

/// How gray levels become black and white dots.
enum Dither {
  /// Error diffusion that spreads each dot's rounding error to its neighbors.
  floydSteinberg('floyd-steinberg'),

  /// Lighter error diffusion that keeps contrast in logos.
  atkinson('atkinson'),

  /// Plain cut-off at 50 percent gray.
  threshold('threshold');

  const Dither(this.json);

  /// The spelling in the JSON document.
  final String json;
}

/// One element of a receipt.
sealed class Node {
  const Node();

  /// The node as a JSON object, with unset fields omitted.
  Map<String, Object?> toJson();
}

/// A node with the style fields shared by every content node.
sealed class _StyledNode extends Node {
  const _StyledNode({
    this.justify,
    this.alignItems,
    this.gap,
    this.padding,
    this.width,
    this.flexGrow,
    this.flexShrink,
    this.alignSelf,
    this.size,
    this.bold,
    this.underline,
    this.invert,
    this.font,
    this.align,
    this.wrap,
    this.overflow,
  });

  /// Distribution of children along the main axis, for containers.
  final Justify? justify;

  /// Alignment of children on the cross axis, for containers.
  final AlignItems? alignItems;

  /// Space between children, for containers.
  final Length? gap;

  /// Space inside the container on every side, for containers.
  final Length? padding;

  /// Width of this node.
  final Length? width;

  /// Share of free space this node takes.
  final int? flexGrow;

  /// Share of overflow this node gives up.
  final int? flexShrink;

  /// Alignment of this node on its container's cross axis.
  final AlignItems? alignSelf;

  /// Character magnification as `(width, height)`.
  final (int, int)? size;

  /// Bold text.
  final bool? bold;

  /// Underlined text.
  final bool? underline;

  /// White text on black.
  final bool? invert;

  /// Printer font.
  final Font? font;

  /// Horizontal alignment of text within its box.
  final TextAlign? align;

  /// Whether long text wraps onto more lines.
  final bool? wrap;

  /// What happens to a line wider than its box.
  final Overflow? overflow;

  Map<String, Object?> get _styleJson => {
    if (justify != null) 'justify': justify!.json,
    if (alignItems != null) 'align_items': alignItems!.json,
    if (gap != null) 'gap': gap!.toJson(),
    if (padding != null) 'padding': padding!.toJson(),
    if (width != null) 'width': width!.toJson(),
    if (flexGrow != null) 'flex_grow': flexGrow,
    if (flexShrink != null) 'flex_shrink': flexShrink,
    if (alignSelf != null) 'align_self': alignSelf!.json,
    if (size != null) 'size': [size!.$1, size!.$2],
    if (bold != null) 'bold': bold,
    if (underline != null) 'underline': underline,
    if (invert != null) 'invert': invert,
    if (font != null) 'font': font!.json,
    if (align != null) 'align': align!.json,
    if (wrap != null) 'wrap': wrap,
    if (overflow != null) 'overflow': overflow!.json,
  };

  /// The node's JSON object: `type` first, then the style when it is set.
  Map<String, Object?> styledJson(String type) {
    final style = _styleJson;
    final json = <String, Object?>{'type': type};
    if (style.isNotEmpty) {
      json['style'] = style;
    }
    return json;
  }
}

/// Stacks children vertically.
final class Column extends _StyledNode {
  const Column({
    required this.children,
    super.justify,
    super.alignItems,
    super.gap,
    super.padding,
    super.width,
    super.flexGrow,
    super.flexShrink,
    super.alignSelf,
    super.size,
    super.bold,
    super.underline,
    super.invert,
    super.font,
    super.align,
    super.wrap,
    super.overflow,
  });

  /// The nodes inside this column, in order.
  final List<Node> children;

  @override
  Map<String, Object?> toJson() {
    final json = styledJson('column');
    if (children.isNotEmpty) {
      json['children'] = [for (final child in children) child.toJson()];
    }
    return json;
  }
}

/// Places children side by side.
final class Row extends _StyledNode {
  const Row({
    required this.children,
    super.justify,
    super.alignItems,
    super.gap,
    super.padding,
    super.width,
    super.flexGrow,
    super.flexShrink,
    super.alignSelf,
    super.size,
    super.bold,
    super.underline,
    super.invert,
    super.font,
    super.align,
    super.wrap,
    super.overflow,
  });

  /// The nodes inside this row, in order.
  final List<Node> children;

  @override
  Map<String, Object?> toJson() {
    final json = styledJson('row');
    if (children.isNotEmpty) {
      json['children'] = [for (final child in children) child.toJson()];
    }
    return json;
  }
}

/// A run of text.
final class Text extends _StyledNode {
  const Text(
    this.content, {
    super.width,
    super.flexGrow,
    super.flexShrink,
    super.alignSelf,
    super.size,
    super.bold,
    super.underline,
    super.invert,
    super.font,
    super.align,
    super.wrap,
    super.overflow,
  });

  /// The text to print.
  final String content;

  @override
  Map<String, Object?> toJson() {
    final json = <String, Object?>{'type': 'text', 'content': content};
    final style = _styleJson;
    if (style.isNotEmpty) {
      json['style'] = style;
    }
    return json;
  }
}

/// A full-width line.
final class Divider extends _StyledNode {
  const Divider({
    this.fill,
    super.width,
    super.flexGrow,
    super.flexShrink,
    super.alignSelf,
    super.size,
    super.bold,
    super.underline,
    super.invert,
    super.font,
    super.align,
    super.wrap,
    super.overflow,
  });

  /// The printable character the line is made of, or null for the default.
  final String? fill;

  @override
  Map<String, Object?> toJson() {
    final json = <String, Object?>{'type': 'divider'};
    if (fill != null) {
      json['char'] = fill;
    }
    final style = _styleJson;
    if (style.isNotEmpty) {
      json['style'] = style;
    }
    return json;
  }
}

/// Flexible empty space.
final class Spacer extends _StyledNode {
  const Spacer({
    super.width,
    super.flexGrow,
    super.flexShrink,
    super.alignSelf,
    super.size,
    super.bold,
    super.underline,
    super.invert,
    super.font,
    super.align,
    super.wrap,
    super.overflow,
  });

  @override
  Map<String, Object?> toJson() => styledJson('spacer');
}

/// A picture, dithered to black and white.
final class Image extends _StyledNode {
  const Image(
    Uint8List bytes, {
    this.targetWidth,
    this.dither,
    super.width,
    super.flexGrow,
    super.flexShrink,
    super.alignSelf,
    super.size,
    super.bold,
    super.underline,
    super.invert,
    super.font,
    super.align,
    super.wrap,
    super.overflow,
  }) : _bytes = bytes,
       _data = null;

  /// Uses a standard padded base64 string the caller already has.
  const Image.base64(
    String data, {
    this.targetWidth,
    this.dither,
    super.width,
    super.flexGrow,
    super.flexShrink,
    super.alignSelf,
    super.size,
    super.bold,
    super.underline,
    super.invert,
    super.font,
    super.align,
    super.wrap,
    super.overflow,
  }) : _data = data,
       _bytes = null;

  final Uint8List? _bytes;
  final String? _data;

  /// Target width in dots, or null for the image's own width.
  final int? targetWidth;

  /// The dithering method, or null for the printer's default.
  final Dither? dither;

  /// The image as standard padded base64, whether built from bytes or a string.
  String get data => _data ?? base64Encode(_bytes!);

  @override
  Map<String, Object?> toJson() {
    final json = <String, Object?>{'type': 'image', 'data': data};
    if (targetWidth != null) {
      json['width'] = targetWidth;
    }
    if (dither != null) {
      json['dither'] = dither!.json;
    }
    final style = _styleJson;
    if (style.isNotEmpty) {
      json['style'] = style;
    }
    return json;
  }
}

/// A QR code.
final class Qr extends _StyledNode {
  const Qr(
    this.data, {
    this.module,
    this.ecc,
    super.width,
    super.flexGrow,
    super.flexShrink,
    super.alignSelf,
    super.size,
    super.bold,
    super.underline,
    super.invert,
    super.font,
    super.align,
    super.wrap,
    super.overflow,
  });

  /// The payload to encode.
  final String data;

  /// The size of one module in dots, or null for the default.
  final int? module;

  /// The error correction level, or null for the default.
  final Ecc? ecc;

  @override
  Map<String, Object?> toJson() {
    final json = <String, Object?>{'type': 'qr', 'data': data};
    if (module != null) {
      json['module'] = module;
    }
    if (ecc != null) {
      json['ecc'] = ecc!.json;
    }
    final style = _styleJson;
    if (style.isNotEmpty) {
      json['style'] = style;
    }
    return json;
  }
}

/// A one-dimensional barcode.
final class Barcode extends _StyledNode {
  const Barcode(
    this.kind,
    this.data, {
    this.height,
    this.hri,
    super.width,
    super.flexGrow,
    super.flexShrink,
    super.alignSelf,
    super.size,
    super.bold,
    super.underline,
    super.invert,
    super.font,
    super.align,
    super.wrap,
    super.overflow,
  });

  /// The symbology.
  final BarcodeKind kind;

  /// The payload to encode.
  final String data;

  /// The bar height in dots, or null for the default.
  final int? height;

  /// Where the human-readable text goes, or null for the default.
  final Hri? hri;

  @override
  Map<String, Object?> toJson() {
    final json = <String, Object?>{
      'type': 'barcode',
      'kind': kind.json,
      'data': data,
    };
    if (height != null) {
      json['height'] = height;
    }
    if (hri != null) {
      json['hri'] = hri!.json;
    }
    final style = _styleJson;
    if (style.isNotEmpty) {
      json['style'] = style;
    }
    return json;
  }
}

/// Advances the paper by blank lines.
final class Feed extends Node {
  const Feed(this.lines);

  /// The number of blank lines.
  final int lines;

  @override
  Map<String, Object?> toJson() => {'type': 'feed', 'lines': lines};
}

/// Cuts the paper.
final class Cut extends Node {
  const Cut({this.mode});

  /// The cut style, or null for the printer's default.
  final CutMode? mode;

  @override
  Map<String, Object?> toJson() {
    final json = <String, Object?>{'type': 'cut'};
    if (mode != null) {
      json['mode'] = mode!.json;
    }
    return json;
  }
}

/// Opens the cash drawer.
final class Drawer extends Node {
  const Drawer({this.pin});

  /// The connector pin driving the drawer, or null for the default.
  final int? pin;

  @override
  Map<String, Object?> toJson() {
    final json = <String, Object?>{'type': 'drawer'};
    if (pin != null) {
      json['pin'] = pin;
    }
    return json;
  }
}

/// Bytes sent unchanged to one printer protocol.
final class Raw extends Node {
  const Raw({this.escpos, this.starprnt});

  /// The ESC/POS bytes, or null when the document has no ESC/POS command.
  final Uint8List? escpos;

  /// The StarPRNT bytes, or null when the document has no StarPRNT command.
  final Uint8List? starprnt;

  @override
  Map<String, Object?> toJson() {
    final json = <String, Object?>{'type': 'raw'};
    if (escpos != null) {
      json['escpos'] = base64Encode(escpos!);
    }
    if (starprnt != null) {
      json['starprnt'] = base64Encode(starprnt!);
    }
    return json;
  }
}

/// A receipt: one document with a root node.
final class Receipt {
  /// Builds a column root holding [children].
  const Receipt(List<Node> children) : _children = children, _root = null;

  /// Wraps [root] as the document's root node.
  const Receipt.root(Node root) : _root = root, _children = null;

  final List<Node>? _children;
  final Node? _root;

  /// The document's root node.
  Node get root => _root ?? Column(children: _children!);

  /// The receipt as a JSON document.
  Map<String, Object?> toJson() => {'schema': 1, 'root': root.toJson()};
}
