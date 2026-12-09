import 'package:slipkit/slipkit.dart';
import 'package:test/test.dart';

void main() {
  test('the bundled profiles come back in order with their aliases', () async {
    final profiles = await Slipkit.profiles();
    expect(profiles.length, greaterThan(50));
    final first = profiles.first;
    expect(first.id, 'generic-80mm');
    expect(first.name, isNotEmpty);
    expect(first.vendor, 'Generic');
    expect(first.protocol, ProfileProtocol.escpos);
    final tmT88V = profiles.firstWhere((profile) => profile.id == 'TM-T88V');
    expect(tmT88V.aliases, ['TM-T88VI', 'TM-T88VII']);
    final tsp100iv = profiles.firstWhere((profile) => profile.id == 'TSP100IV');
    expect(tsp100iv.protocol, ProfileProtocol.starprnt);
    expect(tsp100iv.aliases, isEmpty);
  });
}
