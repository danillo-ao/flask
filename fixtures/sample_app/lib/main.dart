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

class SampleApp extends StatelessWidget {
  const SampleApp({super.key});

  @override
  Widget build(BuildContext context) => const MaterialApp(
    home: Scaffold(body: Center(child: Text('Flask sample app'))),
  );
}
