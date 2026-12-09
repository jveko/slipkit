/// How a document becomes printer bytes.
enum RenderMode {
  /// Prints natively where the profile can, and draws the rest.
  auto('auto'),

  /// Prints every band with the profile's own commands.
  native('native'),

  /// Draws every content band and prints it as a raster image.
  raster('raster');

  const RenderMode(this.json);

  /// The spelling in the options JSON.
  final String json;
}

/// How one call lowers a document.
///
/// A call without options sends no options at all, which the library reads as
/// the defaults. An explicit object always carries the mode and the drawer
/// timings, and carries the cut feed only when it is set.
final class RenderOptions {
  /// Builds options, defaulting to the automatic mode and the facade defaults.
  const RenderOptions({
    this.mode = RenderMode.auto,
    this.cutFeedLines,
    this.drawerOnMs = 100,
    this.drawerOffMs = 500,
  });

  /// The render mode.
  final RenderMode mode;

  /// Feed lines printed before a cut, or null for the profile's default.
  final int? cutFeedLines;

  /// How long the drawer pin is held on, in milliseconds.
  final int drawerOnMs;

  /// How long the drawer pin stays off between pulses, in milliseconds.
  final int drawerOffMs;

  /// The options as the facade reads them.
  Map<String, Object?> toJson() {
    final json = <String, Object?>{
      'mode': mode.json,
      'drawer_on_ms': drawerOnMs,
      'drawer_off_ms': drawerOffMs,
    };
    final cutFeedLines = this.cutFeedLines;
    if (cutFeedLines != null) {
      json['cut_feed_lines'] = cutFeedLines;
    }
    return json;
  }
}
