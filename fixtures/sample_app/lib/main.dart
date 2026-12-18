import 'dart:developer' as developer;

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

class SampleApp extends StatelessWidget {
  const SampleApp({super.key});

  @override
  Widget build(BuildContext context) => const MaterialApp(
    home: Scaffold(body: Center(child: Text('Flask sample app'))),
  );
}
