import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:slipkit_example/main.dart';

void main() {
  LiveTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('the app shows the preview', (tester) async {
    await tester.pumpWidget(const SlipkitExampleApp());
    expect(find.byType(CircularProgressIndicator), findsOneWidget);
    await tester.pumpAndSettle(
      const Duration(milliseconds: 20),
      EnginePhase.sendSemanticsUpdate,
      const Duration(seconds: 30),
    );
    expect(find.byType(Image), findsOneWidget);
    expect(find.text('TM-T88V'), findsOneWidget);
  });
}
