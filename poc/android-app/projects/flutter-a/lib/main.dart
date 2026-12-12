import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

/// Must stay 0 for a project that was never opened before in its own engine.
int openedBefore = 0;

void main() => runApp(const ProjectApp());

class ProjectApp extends StatefulWidget {
  const ProjectApp({super.key});

  @override
  State<ProjectApp> createState() => _ProjectAppState();
}

class _ProjectAppState extends State<ProjectApp> {
  int count = 0;
  String asset = 'loading';
  Timer? timer;

  @override
  void initState() {
    super.initState();
    timer = Timer.periodic(const Duration(seconds: 1), (_) => debugPrint('tick Alpha'));
    rootBundle.loadString('assets/hello.txt').then(
          (s) => setState(() => asset = s.trim()),
          onError: (Object e) => setState(() => asset = 'missing'),
        );
    WidgetsBinding.instance.addPostFrameCallback((_) {
      debugPrint('shown Alpha global=${openedBefore == 0 ? 'none' : openedBefore} at=${DateTime.now().millisecondsSinceEpoch}');
      openedBefore++;
    });
  }

  @override
  void dispose() {
    timer?.cancel();
    super.dispose();
  }

  Widget button(String label, VoidCallback onTap) => Semantics(
        button: true,
        child: GestureDetector(
          onTap: onTap,
          child: Container(
            margin: const EdgeInsets.only(top: 12),
            padding: const EdgeInsets.all(14),
            color: const Color(0xFF5C6BC0),
            child: Text(label, style: const TextStyle(color: Color(0xFFFFFFFF), fontSize: 18)),
          ),
        ),
      );

  @override
  Widget build(BuildContext context) {
    const style = TextStyle(color: Color(0xFF000000), fontSize: 20);
    return Directionality(
      textDirection: TextDirection.ltr,
      child: Container(
        color: const Color(0xFFFFFFFF),
        padding: const EdgeInsets.fromLTRB(20, 140, 20, 20),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const Text('Alpha edit 5', style: TextStyle(color: Color(0xFF000000), fontSize: 28)),
            Text('Count: $count', style: style),
            Text('Asset: $asset', style: style),
            button('Add one', () => setState(() => count++)),
            button('Throw in Alpha', () => throw StateError('POC-05 error in Alpha')),
          ],
        ),
      ),
    );
  }
}
