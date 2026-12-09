import 'exceptions.dart';

/// How a printer profile prints.
enum ProfileProtocol {
  /// ESC/POS commands.
  escpos,

  /// StarPRNT commands.
  starprnt,
}

/// One bundled printer profile, as the library describes it.
final class ProfileInfo {
  /// Builds a profile from its parts.
  const ProfileInfo({
    required this.id,
    required this.name,
    required this.vendor,
    required this.protocol,
    required this.aliases,
  });

  /// Parses one entry of the profile list.
  ///
  /// # Errors
  ///
  /// Throws a [SlipkitException] of kind [ErrorKind.unknown] when the body
  /// names a protocol this package does not know.
  factory ProfileInfo.fromJson(Map<String, Object?> json) => ProfileInfo(
    id: json['id'] as String,
    name: json['name'] as String,
    vendor: json['vendor'] as String,
    protocol: switch (json['protocol']) {
      'escpos' => ProfileProtocol.escpos,
      'starprnt' => ProfileProtocol.starprnt,
      final protocol => throw SlipkitException(
        kind: ErrorKind.unknown,
        message: 'profile ${json['id']} speaks an unknown protocol: $protocol',
      ),
    },
    aliases: List<String>.from(json['aliases'] as List<Object?>),
  );

  /// The profile's stable id, such as `TM-T88V`.
  final String id;

  /// The profile's display name.
  final String name;

  /// The vendor the profile describes.
  final String vendor;

  /// The command language the profile speaks.
  final ProfileProtocol protocol;

  /// Other model names that resolve to this profile.
  final List<String> aliases;
}
