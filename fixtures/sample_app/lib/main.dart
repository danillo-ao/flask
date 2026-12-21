import 'dart:convert';
import 'dart:developer' as developer;
import 'dart:io';

import 'package:flutter/material.dart';

void main() => runApp(const SampleApp());

// Hooks the integration tests call through VM Service `evaluate`, so the
// app emits output on demand without any UI interaction.
// ignore: avoid_print
void flaskPrint(String message) => print(message);

void flaskLog(String message, String name, int level) =>
    developer.log(message, name: name, level: level);

void flaskLayoutError() => FlutterError.reportError(
  FlutterErrorDetails(
    exception: FlutterError(
      'A RenderFlex overflowed by 10 pixels on the right.',
    ),
  ),
);

// HTTP hooks for SPEC-0004: plain dart:io requests, fired on demand.
Future<void> flaskHttpGet(String url) async {
  final client = HttpClient();
  try {
    final r = await (await client.getUrl(Uri.parse(url))).close();
    await r.drain<void>();
  } on Object {
    // the failed transaction is what the profiler records
  } finally {
    client.close();
  }
}

Future<void> flaskHttpPost(String url, String json) async {
  final client = HttpClient();
  try {
    final req = await client.postUrl(Uri.parse(url));
    req.headers.contentType = ContentType.json;
    req.add(utf8.encode(json));
    await (await req.close()).drain<void>();
  } on Object {
    // see flaskHttpGet
  } finally {
    client.close();
  }
}

// `--dart-define=FLASK_SCREEN=jank` opens the jank screen directly (SPEC-0007 CA-07);
// `FLASK_SCREEN=counter` opens the counter screen (SPEC-0010 CA-07).
const _startScreen = String.fromEnvironment('FLASK_SCREEN');

class SampleApp extends StatelessWidget {
  const SampleApp({super.key});

  @override
  Widget build(BuildContext context) => MaterialApp(
    home: switch (_startScreen) {
      'jank' => const JankScreen(),
      'counter' => const CounterScreen(),
      _ => const HomeScreen(),
    },
  );
}

class HomeScreen extends StatelessWidget {
  const HomeScreen({super.key});

  @override
  Widget build(BuildContext context) => Scaffold(
    body: Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          const Text('Flask sample app'),
          TextButton(
            onPressed: () => Navigator.of(context).push(
              MaterialPageRoute<void>(builder: (_) => const JankScreen()),
            ),
            child: const Text('Jank'),
          ),
          TextButton(
            onPressed: () => Navigator.of(context).push(
              MaterialPageRoute<void>(builder: (_) => const CounterScreen()),
            ),
            child: const Text('Contador'),
          ),
          // No tooltip on purpose: the accessibility audit lists it as missing-label (SPEC-0012 CA-09).
          IconButton(onPressed: () {}, icon: const Icon(Icons.info_outline)),
        ],
      ),
    ),
  );
}

/// Rebuilds every frame and burns 30 ms of UI thread in each build, so every
/// frame misses the budget of any display (SPEC-0007 CA-07).
class JankScreen extends StatefulWidget {
  const JankScreen({super.key});

  @override
  State<JankScreen> createState() => _JankScreenState();
}

class _JankScreenState extends State<JankScreen>
    with SingleTickerProviderStateMixin {
  late final _ticker = AnimationController(
    vsync: this,
    duration: const Duration(seconds: 1),
  )..repeat();

  @override
  void dispose() {
    _ticker.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('Jank')),
    body: Center(
      child: AnimatedBuilder(
        animation: _ticker,
        builder: (_, _) {
          final watch = Stopwatch()..start();
          while (watch.elapsedMilliseconds < 30) {}
          return Text('${(_ticker.value * 100).round()}');
        },
      ),
    ),
  );
}

/// A counter whose label rebuilds on each tap, for rebuild stats (SPEC-0010 CA-07).
class CounterScreen extends StatefulWidget {
  const CounterScreen({super.key});

  @override
  State<CounterScreen> createState() => _CounterScreenState();
}

class _CounterScreenState extends State<CounterScreen> {
  int _count = 0;

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('Contador')),
    body: Center(child: Text('$_count')),
    floatingActionButton: FloatingActionButton(
      onPressed: () => setState(() => _count++),
      child: const Text('+'),
    ),
  );
}
