/// Reference to a Dart VM isolate (glossary: Isolate).
final class IsolateRef {
  const IsolateRef({required this.id, required this.name});
  final String id;
  final String name;

  @override
  bool operator ==(Object other) =>
      other is IsolateRef && other.id == id && other.name == name;
  @override
  int get hashCode => Object.hash(id, name);
  @override
  String toString() => 'IsolateRef($id, $name)';
}
